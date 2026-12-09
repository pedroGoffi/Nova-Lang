# Nova ORM

PostgreSQL-first ORM primitives for Nova:

- fixed-size libpq connection pools;
- parameter binding through PostgreSQL's extended query protocol;
- RAII for pools, parameters and result sets;
- identifier validation before SQL construction;
- task-backed asynchronous queries with one native worker per available pool
  connection;
- compile-time `@Entity` metadata with no runtime reflection cost;
- generated `select_sql`, `columns` and typed `from_row(&Row)` model methods.

`@Entity(table="accounts")` can override the default class-name table.

```toml
nova_orm = { path = "../../../packages/nova_orm" }
```

```nova
use nova_orm::postgres::{connect, Query};

let pool = connect(database_url, 8)?;
let mut query = Query::select("accounts")?;
query.where_integer("id", 42)?;
let result = query.fetch(&pool)?;
```

The package links `libpq` only for executables that use the reachable
PostgreSQL API. Install PostgreSQL client development files (`libpq`) on the
build host.
