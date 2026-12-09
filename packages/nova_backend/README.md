# Nova Backend

`nova_backend` follows Laravel's application shape and Go's HTTP contracts:

- `Application::configure(...)` is the bootstrap kernel.
- `Route::get(...)`, `Route::post(...)` and `Route::middleware(...)` are the
  route facade.
- controllers are ordinary Nova classes registered from a routes class.
- `Request` models the incoming request.
- `ResponseWriter` is the Go-style `(&Request, &mut ResponseWriter) -> ()`
  handler boundary.
- `Handler` and `Middleware` are Nova traits dispatched through `&dyn Handler`
  and `&dyn Middleware`; function callbacks are only ergonomic adapters.
- `HttpResponse` remains available for helpers such as `ok`, `json` and
  `created`.
- `Container` and `Application::provider(...)` provide the service-provider
  registration seam.
- `HttpServer` owns the TCP accept loop and uses the STD `Writer` and socket
  traits at the transport boundary.
- `database::Database` owns a PostgreSQL pool from `nova_orm`; it exposes
  parameterized sync queries and task-backed async queries for handlers.
- `spring::SpringBootApplication`, `RestController`, `GetMapping`,
  `Service` and `Repository` are Nova annotations. Their processors generate
  route registration and the application entrypoint during compile time.

Run the complete example with:

```bash
cargo run -- run examples/features/backend
curl http://127.0.0.1:3000/
curl http://127.0.0.1:3000/api/health
```

The current implementation covers HTTP/1.1 request-line/body parsing, exact
method/path routing, middleware guards, response writing and one connection at
a time. Database queries already use a fixed native pool and worker-backed
async operations; the HTTP accept loop remains a separate next step for
per-connection worker scheduling.

Minimal Spring-style application:

```nova
@RestController(path="/users")
class UserController {}

impl UserController {
    @GetMapping("/")
    static fn list(request: &Request, response: &mut ResponseWriter) -> () {
        response.text("users");
        return;
    }
}

@SpringBootApplication(name="Users", start=true)
class Application {}
```
