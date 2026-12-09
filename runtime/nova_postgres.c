#define _POSIX_C_SOURCE 200809L

#include <libpq-fe.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/*
 * PostgreSQL is deliberately kept behind one small C boundary.  Nova owns the
 * public types and lifetimes; libpq owns wire protocol, TLS, authentication
 * and server-version details.  The adapter never interpolates user values into
 * SQL: every value reaches PQexecParams as a separate parameter.
 */

typedef struct NovaPgParams {
    char **values;
    int count;
    int capacity;
} NovaPgParams;

typedef struct NovaPgPool {
    PGconn **connections;
    unsigned char *busy;
    size_t count;
    size_t next;
    pthread_mutex_t lock;
    pthread_cond_t changed;
    char *error;
    bool closed;
} NovaPgPool;

typedef struct NovaPgAsync {
    NovaPgPool *pool;
    size_t connection;
    char *sql;
    NovaPgParams *params;
    PGresult *result;
    char *error;
    pthread_t worker;
    pthread_mutex_t lock;
    bool done;
} NovaPgAsync;

// The embedded-std loader historically exposed this ABI as
// __nova_std__postgres____*. Keep that stable spelling while the compiler
// also recognizes the normalized __nova_postgres____* form.
#define __nova_postgres____pg_connect __nova_std__postgres____pg_connect
#define __nova_postgres____pg_connected __nova_std__postgres____pg_connected
#define __nova_postgres____pg_error __nova_std__postgres____pg_error
#define __nova_postgres____pg_close __nova_std__postgres____pg_close
#define __nova_postgres____pg_params_new __nova_std__postgres____pg_params_new
#define __nova_postgres____pg_params_count __nova_std__postgres____pg_params_count
#define __nova_postgres____pg_bind_text __nova_std__postgres____pg_bind_text
#define __nova_postgres____pg_bind_i64 __nova_std__postgres____pg_bind_i64
#define __nova_postgres____pg_bind_bool __nova_std__postgres____pg_bind_bool
#define __nova_postgres____pg_bind_f64 __nova_std__postgres____pg_bind_f64
#define __nova_postgres____pg_bind_null __nova_std__postgres____pg_bind_null
#define __nova_postgres____pg_params_free __nova_std__postgres____pg_params_free
#define __nova_postgres____pg_query __nova_std__postgres____pg_query
#define __nova_postgres____pg_result_status __nova_std__postgres____pg_result_status
#define __nova_postgres____pg_result_error __nova_std__postgres____pg_result_error
#define __nova_postgres____pg_result_sqlstate __nova_std__postgres____pg_result_sqlstate
#define __nova_postgres____pg_result_free __nova_std__postgres____pg_result_free
#define __nova_postgres____pg_affected __nova_std__postgres____pg_affected
#define __nova_postgres____pg_rows __nova_std__postgres____pg_rows
#define __nova_postgres____pg_columns __nova_std__postgres____pg_columns
#define __nova_postgres____pg_column_index __nova_std__postgres____pg_column_index
#define __nova_postgres____pg_column_name __nova_std__postgres____pg_column_name
#define __nova_postgres____pg_is_null __nova_std__postgres____pg_is_null
#define __nova_postgres____pg_cell_text __nova_std__postgres____pg_cell_text
#define __nova_postgres____pg_cell_i64_valid __nova_std__postgres____pg_cell_i64_valid
#define __nova_postgres____pg_cell_i64 __nova_std__postgres____pg_cell_i64
#define __nova_postgres____pg_cell_bool_valid __nova_std__postgres____pg_cell_bool_valid
#define __nova_postgres____pg_cell_bool __nova_std__postgres____pg_cell_bool
#define __nova_postgres____pg_valid_identifier __nova_std__postgres____pg_valid_identifier
#define __nova_postgres____pg_transaction __nova_std__postgres____pg_transaction
#define __nova_postgres____pg_pool_connect __nova_std__postgres____pg_pool_connect
#define __nova_postgres____pg_pool_connected __nova_std__postgres____pg_pool_connected
#define __nova_postgres____pg_pool_error __nova_std__postgres____pg_pool_error
#define __nova_postgres____pg_pool_size __nova_std__postgres____pg_pool_size
#define __nova_postgres____pg_pool_query __nova_std__postgres____pg_pool_query
#define __nova_postgres____pg_pool_async_start __nova_std__postgres____pg_pool_async_start
#define __nova_postgres____pg_async_done __nova_std__postgres____pg_async_done
#define __nova_postgres____pg_async_error __nova_std__postgres____pg_async_error
#define __nova_postgres____pg_async_result __nova_std__postgres____pg_async_result
#define __nova_postgres____pg_pool_close __nova_std__postgres____pg_pool_close

static uint64_t to_handle(const void *value) {
    return (uint64_t)(uintptr_t)value;
}

static void *from_handle(uint64_t value) {
    return (void *)(uintptr_t)value;
}

static char *copy_text(const char *value) {
    if (value == NULL) {
        return NULL;
    }
    size_t length = strlen(value);
    char *copy = malloc(length + 1);
    if (copy == NULL) {
        return NULL;
    }
    memcpy(copy, value, length + 1);
    return copy;
}

static void params_destroy(NovaPgParams *params) {
    if (params == NULL) {
        return;
    }
    for (int index = 0; index < params->count; ++index) {
        free(params->values[index]);
    }
    free(params->values);
    free(params);
}

static NovaPgParams *params_clone(const NovaPgParams *source) {
    NovaPgParams *copy = calloc(1, sizeof(*copy));
    if (copy == NULL) {
        return NULL;
    }
    if (source == NULL || source->count == 0) {
        return copy;
    }
    copy->capacity = source->count;
    copy->count = source->count;
    copy->values = calloc((size_t)copy->capacity, sizeof(*copy->values));
    if (copy->values == NULL) {
        params_destroy(copy);
        return NULL;
    }
    for (int index = 0; index < source->count; ++index) {
        if (source->values[index] != NULL) {
            copy->values[index] = copy_text(source->values[index]);
            if (copy->values[index] == NULL) {
                params_destroy(copy);
                return NULL;
            }
        }
    }
    return copy;
}

static bool params_append(NovaPgParams *params, const char *value) {
    if (params == NULL) {
        return false;
    }
    if (params->count == params->capacity) {
        int next = params->capacity == 0 ? 8 : params->capacity * 2;
        char **values = realloc(params->values, (size_t)next * sizeof(*values));
        if (values == NULL) {
            return false;
        }
        params->values = values;
        params->capacity = next;
    }
    if (value != NULL) {
        params->values[params->count] = copy_text(value);
        if (params->values[params->count] == NULL) {
            return false;
        }
    } else {
        params->values[params->count] = NULL;
    }
    params->count += 1;
    return true;
}

static PGresult *query(PGconn *connection, const char *sql, const NovaPgParams *params) {
    if (connection == NULL || sql == NULL) {
        return NULL;
    }
    int count = params == NULL ? 0 : params->count;
    const char *const *values = params == NULL ? NULL : (const char *const *)params->values;
    return PQexecParams(connection, sql, count, NULL, values, NULL, NULL, 0);
}

static void pool_set_error(NovaPgPool *pool, const char *message) {
    if (pool == NULL) {
        return;
    }
    char *copy = copy_text(message == NULL ? "unknown PostgreSQL error" : message);
    if (copy == NULL) {
        return;
    }
    free(pool->error);
    pool->error = copy;
}

static bool pool_acquire(NovaPgPool *pool, size_t *connection) {
    if (pool == NULL || connection == NULL) {
        return false;
    }
    pthread_mutex_lock(&pool->lock);
    for (;;) {
        if (pool->closed || pool->count == 0) {
            pthread_mutex_unlock(&pool->lock);
            return false;
        }
        for (size_t offset = 0; offset < pool->count; ++offset) {
            size_t index = (pool->next + offset) % pool->count;
            if (!pool->busy[index]) {
                pool->busy[index] = 1;
                pool->next = (index + 1) % pool->count;
                *connection = index;
                pthread_mutex_unlock(&pool->lock);
                return true;
            }
        }
        pthread_cond_wait(&pool->changed, &pool->lock);
    }
}

static bool pool_try_acquire(NovaPgPool *pool, size_t *connection) {
    if (pool == NULL || connection == NULL) {
        return false;
    }
    pthread_mutex_lock(&pool->lock);
    if (pool->closed || pool->count == 0) {
        pthread_mutex_unlock(&pool->lock);
        return false;
    }
    for (size_t offset = 0; offset < pool->count; ++offset) {
        size_t index = (pool->next + offset) % pool->count;
        if (!pool->busy[index]) {
            pool->busy[index] = 1;
            pool->next = (index + 1) % pool->count;
            *connection = index;
            pthread_mutex_unlock(&pool->lock);
            return true;
        }
    }
    pthread_mutex_unlock(&pool->lock);
    return false;
}

static void pool_release(NovaPgPool *pool, size_t connection) {
    if (pool == NULL) {
        return;
    }
    pthread_mutex_lock(&pool->lock);
    if (connection < pool->count) {
        pool->busy[connection] = 0;
    }
    pthread_cond_broadcast(&pool->changed);
    pthread_mutex_unlock(&pool->lock);
}

uint64_t __nova_postgres____pg_connect(const char *dsn) {
    PGconn *connection = PQconnectdb(dsn == NULL ? "" : dsn);
    return to_handle(connection);
}

bool __nova_postgres____pg_connected(uint64_t handle) {
    PGconn *connection = from_handle(handle);
    return connection != NULL && PQstatus(connection) == CONNECTION_OK;
}

uint64_t __nova_postgres____pg_error(uint64_t handle) {
    PGconn *connection = from_handle(handle);
    return to_handle(connection == NULL ? NULL : PQerrorMessage(connection));
}

void __nova_postgres____pg_close(uint64_t handle) {
    PGconn *connection = from_handle(handle);
    if (connection != NULL) {
        PQfinish(connection);
    }
}

uint64_t __nova_postgres____pg_params_new(void) {
    return to_handle(calloc(1, sizeof(NovaPgParams)));
}

int32_t __nova_postgres____pg_params_count(uint64_t handle) {
    NovaPgParams *params = from_handle(handle);
    return params == NULL ? 0 : params->count;
}

bool __nova_postgres____pg_bind_text(uint64_t handle, const char *value) {
    return params_append(from_handle(handle), value == NULL ? "" : value);
}

bool __nova_postgres____pg_bind_i64(uint64_t handle, int64_t value) {
    char buffer[64];
    int written = snprintf(buffer, sizeof(buffer), "%lld", (long long)value);
    return written > 0 && (size_t)written < sizeof(buffer)
        && params_append(from_handle(handle), buffer);
}

bool __nova_postgres____pg_bind_bool(uint64_t handle, bool value) {
    return params_append(from_handle(handle), value ? "true" : "false");
}

bool __nova_postgres____pg_bind_f64(uint64_t handle, double value) {
    char buffer[96];
    int written = snprintf(buffer, sizeof(buffer), "%.17g", value);
    return written > 0 && (size_t)written < sizeof(buffer)
        && params_append(from_handle(handle), buffer);
}

bool __nova_postgres____pg_bind_null(uint64_t handle) {
    return params_append(from_handle(handle), NULL);
}

void __nova_postgres____pg_params_free(uint64_t handle) {
    params_destroy(from_handle(handle));
}

uint64_t __nova_postgres____pg_query(uint64_t connection, const char *sql, uint64_t params) {
    return to_handle(query(from_handle(connection), sql, from_handle(params)));
}

int32_t __nova_postgres____pg_result_status(uint64_t handle) {
    PGresult *result = from_handle(handle);
    return result == NULL ? -1 : (int32_t)PQresultStatus(result);
}

uint64_t __nova_postgres____pg_result_error(uint64_t handle) {
    PGresult *result = from_handle(handle);
    return to_handle(result == NULL ? NULL : PQresultErrorMessage(result));
}

uint64_t __nova_postgres____pg_result_sqlstate(uint64_t handle) {
    PGresult *result = from_handle(handle);
    return to_handle(result == NULL ? NULL : PQresultErrorField(result, PG_DIAG_SQLSTATE));
}

void __nova_postgres____pg_result_free(uint64_t handle) {
    PGresult *result = from_handle(handle);
    if (result != NULL) {
        PQclear(result);
    }
}

int64_t __nova_postgres____pg_affected(uint64_t handle) {
    PGresult *result = from_handle(handle);
    if (result == NULL) {
        return 0;
    }
    const char *text = PQcmdTuples(result);
    if (text == NULL || text[0] == '\0') {
        return 0;
    }
    return (int64_t)strtoll(text, NULL, 10);
}

int64_t __nova_postgres____pg_rows(uint64_t handle) {
    PGresult *result = from_handle(handle);
    return result == NULL ? 0 : (int64_t)PQntuples(result);
}

int32_t __nova_postgres____pg_columns(uint64_t handle) {
    PGresult *result = from_handle(handle);
    return result == NULL ? 0 : (int32_t)PQnfields(result);
}

int32_t __nova_postgres____pg_column_index(uint64_t handle, const char *name) {
    PGresult *result = from_handle(handle);
    return result == NULL || name == NULL ? -1 : (int32_t)PQfnumber(result, name);
}

uint64_t __nova_postgres____pg_column_name(uint64_t handle, int32_t index) {
    PGresult *result = from_handle(handle);
    return to_handle(result == NULL ? NULL : PQfname(result, index));
}

bool __nova_postgres____pg_is_null(uint64_t handle, int64_t row, int32_t column) {
    PGresult *result = from_handle(handle);
    return result == NULL || row < 0 || column < 0
        || row >= PQntuples(result) || column >= PQnfields(result)
        || PQgetisnull(result, (int)row, column) != 0;
}

uint64_t __nova_postgres____pg_cell_text(uint64_t handle, int64_t row, int32_t column) {
    PGresult *result = from_handle(handle);
    if (result == NULL || row < 0 || column < 0
        || row >= PQntuples(result) || column >= PQnfields(result)
        || PQgetisnull(result, (int)row, column) != 0) {
        return 0;
    }
    return to_handle(PQgetvalue(result, (int)row, column));
}

bool __nova_postgres____pg_cell_i64_valid(uint64_t handle, int64_t row, int32_t column) {
    uint64_t value = __nova_postgres____pg_cell_text(handle, row, column);
    if (value == 0) {
        return false;
    }
    char *end = NULL;
    (void)strtoll(from_handle(value), &end, 10);
    return end != from_handle(value) && end != NULL && *end == '\0';
}

int64_t __nova_postgres____pg_cell_i64(uint64_t handle, int64_t row, int32_t column) {
    uint64_t value = __nova_postgres____pg_cell_text(handle, row, column);
    return value == 0 ? 0 : (int64_t)strtoll(from_handle(value), NULL, 10);
}

bool __nova_postgres____pg_cell_bool_valid(uint64_t handle, int64_t row, int32_t column) {
    uint64_t value = __nova_postgres____pg_cell_text(handle, row, column);
    if (value == 0) {
        return false;
    }
    const char *text = from_handle(value);
    return strcmp(text, "t") == 0 || strcmp(text, "true") == 0
        || strcmp(text, "f") == 0 || strcmp(text, "false") == 0;
}

bool __nova_postgres____pg_cell_bool(uint64_t handle, int64_t row, int32_t column) {
    uint64_t value = __nova_postgres____pg_cell_text(handle, row, column);
    if (value == 0) {
        return false;
    }
    const char *text = from_handle(value);
    return strcmp(text, "t") == 0 || strcmp(text, "true") == 0;
}

bool __nova_postgres____pg_valid_identifier(const char *name) {
    if (name == NULL || name[0] == '\0' || strlen(name) > 63) {
        return false;
    }
    unsigned char first = (unsigned char)name[0];
    if (!((first >= 'a' && first <= 'z') || (first >= 'A' && first <= 'Z') || first == '_')) {
        return false;
    }
    for (const unsigned char *cursor = (const unsigned char *)name + 1; *cursor; ++cursor) {
        if (!((*cursor >= 'a' && *cursor <= 'z') || (*cursor >= 'A' && *cursor <= 'Z')
            || (*cursor >= '0' && *cursor <= '9') || *cursor == '_')) {
            return false;
        }
    }
    return true;
}

bool __nova_postgres____pg_transaction(uint64_t handle, int32_t operation) {
    PGconn *connection = from_handle(handle);
    const char *sql = operation == 1 ? "BEGIN"
        : operation == 2 ? "COMMIT"
        : operation == 3 ? "ROLLBACK" : NULL;
    if (connection == NULL || sql == NULL) {
        return false;
    }
    PGresult *result = PQexec(connection, sql);
    if (result == NULL) {
        return false;
    }
    bool ok = PQresultStatus(result) == PGRES_COMMAND_OK;
    PQclear(result);
    return ok;
}

uint64_t __nova_postgres____pg_pool_connect(const char *dsn, int32_t size) {
    if (size < 1) {
        size = 1;
    }
    if (size > 1024) {
        size = 1024;
    }
    NovaPgPool *pool = calloc(1, sizeof(*pool));
    if (pool == NULL) {
        return 0;
    }
    if (pthread_mutex_init(&pool->lock, NULL) != 0
        || pthread_cond_init(&pool->changed, NULL) != 0) {
        free(pool);
        return 0;
    }
    pool->connections = calloc((size_t)size, sizeof(*pool->connections));
    pool->busy = calloc((size_t)size, sizeof(*pool->busy));
    if (pool->connections == NULL || pool->busy == NULL) {
        free(pool->connections);
        free(pool->busy);
        pthread_cond_destroy(&pool->changed);
        pthread_mutex_destroy(&pool->lock);
        free(pool);
        return 0;
    }
    for (int32_t index = 0; index < size; ++index) {
        pool->connections[index] = PQconnectdb(dsn == NULL ? "" : dsn);
        if (pool->connections[index] == NULL
            || PQstatus(pool->connections[index]) != CONNECTION_OK) {
            pool_set_error(pool, pool->connections[index] == NULL
                ? "could not allocate PostgreSQL connection"
                : PQerrorMessage(pool->connections[index]));
            for (int32_t close = 0; close <= index; ++close) {
                if (pool->connections[close] != NULL) {
                    PQfinish(pool->connections[close]);
                }
            }
            pool->count = 0;
            return to_handle(pool);
        }
        pool->count += 1;
    }
    return to_handle(pool);
}

bool __nova_postgres____pg_pool_connected(uint64_t handle) {
    NovaPgPool *pool = from_handle(handle);
    if (pool == NULL) {
        return false;
    }
    pthread_mutex_lock(&pool->lock);
    bool connected = !pool->closed && pool->count > 0;
    for (size_t index = 0; connected && index < pool->count; ++index) {
        connected = PQstatus(pool->connections[index]) == CONNECTION_OK;
    }
    pthread_mutex_unlock(&pool->lock);
    return connected;
}

uint64_t __nova_postgres____pg_pool_error(uint64_t handle) {
    NovaPgPool *pool = from_handle(handle);
    return to_handle(pool == NULL ? NULL : pool->error);
}

int32_t __nova_postgres____pg_pool_size(uint64_t handle) {
    NovaPgPool *pool = from_handle(handle);
    return pool == NULL ? 0 : (int32_t)pool->count;
}

uint64_t __nova_postgres____pg_pool_query(uint64_t handle, const char *sql, uint64_t params) {
    NovaPgPool *pool = from_handle(handle);
    size_t connection = 0;
    if (!pool_acquire(pool, &connection)) {
        return 0;
    }
    PGresult *result = query(pool->connections[connection], sql, from_handle(params));
    if (result == NULL) {
        pthread_mutex_lock(&pool->lock);
        pool_set_error(pool, PQerrorMessage(pool->connections[connection]));
        pthread_mutex_unlock(&pool->lock);
    }
    pool_release(pool, connection);
    return to_handle(result);
}

static void *async_worker(void *argument) {
    NovaPgAsync *operation = argument;
    PGconn *connection = operation->pool->connections[operation->connection];
    PGresult *result = query(connection, operation->sql, operation->params);
    char *error = result == NULL ? copy_text(PQerrorMessage(connection)) : NULL;
    params_destroy(operation->params);
    free(operation->sql);
    operation->params = NULL;
    operation->sql = NULL;
    pool_release(operation->pool, operation->connection);
    pthread_mutex_lock(&operation->lock);
    operation->result = result;
    operation->error = error;
    operation->done = true;
    pthread_mutex_unlock(&operation->lock);
    return NULL;
}

uint64_t __nova_postgres____pg_pool_async_start(uint64_t handle, const char *sql, uint64_t params) {
    NovaPgPool *pool = from_handle(handle);
    size_t connection = 0;
    if (sql == NULL || !pool_try_acquire(pool, &connection)) {
        return 0;
    }
    NovaPgAsync *operation = calloc(1, sizeof(*operation));
    if (operation == NULL) {
        pool_release(pool, connection);
        return 0;
    }
    operation->pool = pool;
    operation->connection = connection;
    operation->sql = copy_text(sql);
    operation->params = params_clone(from_handle(params));
    if (operation->sql == NULL || operation->params == NULL
        || pthread_mutex_init(&operation->lock, NULL) != 0) {
        free(operation->sql);
        params_destroy(operation->params);
        free(operation);
        pool_release(pool, connection);
        return 0;
    }
    if (pthread_create(&operation->worker, NULL, async_worker, operation) != 0) {
        pthread_mutex_destroy(&operation->lock);
        free(operation->sql);
        params_destroy(operation->params);
        free(operation);
        pool_release(pool, connection);
        return 0;
    }
    return to_handle(operation);
}

bool __nova_postgres____pg_async_done(uint64_t handle) {
    NovaPgAsync *operation = from_handle(handle);
    if (operation == NULL) {
        return true;
    }
    pthread_mutex_lock(&operation->lock);
    bool done = operation->done;
    pthread_mutex_unlock(&operation->lock);
    return done;
}

uint64_t __nova_postgres____pg_async_error(uint64_t handle) {
    NovaPgAsync *operation = from_handle(handle);
    if (operation == NULL) {
        return 0;
    }
    pthread_mutex_lock(&operation->lock);
    uint64_t error = to_handle(operation->error);
    pthread_mutex_unlock(&operation->lock);
    return error;
}

uint64_t __nova_postgres____pg_async_result(uint64_t handle) {
    NovaPgAsync *operation = from_handle(handle);
    if (operation == NULL) {
        return 0;
    }
    pthread_mutex_lock(&operation->lock);
    bool done = operation->done;
    pthread_mutex_unlock(&operation->lock);
    if (!done) {
        return 0;
    }
    (void)pthread_join(operation->worker, NULL);
    pthread_mutex_lock(&operation->lock);
    PGresult *result = operation->result;
    operation->result = NULL;
    pthread_mutex_unlock(&operation->lock);
    pthread_mutex_destroy(&operation->lock);
    free(operation->error);
    free(operation);
    return to_handle(result);
}

void __nova_postgres____pg_pool_close(uint64_t handle) {
    NovaPgPool *pool = from_handle(handle);
    if (pool == NULL) {
        return;
    }
    pthread_mutex_lock(&pool->lock);
    pool->closed = true;
    bool active = true;
    while (active) {
        active = false;
        for (size_t index = 0; index < pool->count; ++index) {
            if (pool->busy[index]) {
                active = true;
                break;
            }
        }
        if (active) {
            pthread_cond_wait(&pool->changed, &pool->lock);
        }
    }
    for (size_t index = 0; index < pool->count; ++index) {
        PQfinish(pool->connections[index]);
    }
    free(pool->connections);
    free(pool->busy);
    free(pool->error);
    pool->connections = NULL;
    pool->busy = NULL;
    pool->count = 0;
    pthread_mutex_unlock(&pool->lock);
    pthread_cond_destroy(&pool->changed);
    pthread_mutex_destroy(&pool->lock);
    free(pool);
}
