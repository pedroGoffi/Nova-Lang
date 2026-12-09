# Laravel-style backend with Go HTTP handlers

This example uses the modular `nova_backend` package. `Application.main()`
configures the application, registers an `AppServiceProvider`, loads routes
from `WebRoutes` and starts the HTTP server on `127.0.0.1:3000`.

Controllers receive a `Request` and a mutable `ResponseWriter`, matching the
small Go `net/http` style while keeping Laravel's route facade and providers.
The router crosses the `dyn Handler` and `dyn Middleware` trait boundaries at
dispatch time.

```bash
cargo run -- run examples/features/backend
curl http://127.0.0.1:3000/
curl http://127.0.0.1:3000/api/health
curl -X POST --data 'hello nova' http://127.0.0.1:3000/api/echo
```

The example demonstrates typed controller handlers, JSON content type,
request-body access, `RouteGroup` prefixes, middleware, service providers,
`&dyn Handler`/`&dyn Middleware` dispatch, the Go-style `ResponseWriter`,
and JSON serialization through the local `packages/json` library.
