# Microservice Patterns

Transactional outbox and inbox, API gateway and discovery, strangler fig, leader election, idempotency and deduplication.

Run any recipe from the `cookbook/` directory: `cargo run --release --example <name>` (the name is the file name without `.rs`). Each file starts with a header: what it shows, `LEVEL`, `COMMON USES` and `Read:` links.

4 examples. A link to a folder is an example split into a crate under `crates/`: run it with `cargo run --release -p <crate>` and check it with `cargo test -p <crate>`.

| Example | What it shows | Level | Common uses | Crates |
|---|---|---|---|---|
| [`transactional_outbox_inbox_sqlite`](transactional_outbox_inbox_sqlite.rs) | transactional OUTBOX + INBOX on SQLite: atomic state+event, leased relays, idempotent consumers, crash injection | intermediate | Debezium outbox event router, Axon/MassTransit/NServiceBus/Wolverine outboxes, Spring Modulith event publication | std only |
| [`api_gateway_service_discovery`](../../crates/cb-api-gateway-service-discovery/) | API gateway and service discovery: routing, TTL registry, load balancing, circuit breaker, bulkhead, retry budget, deadlines, hedging | advanced | Envoy (outlier detection, circuit breaking, retry budgets), Linkerd (P2C + latency, retry budgets), Consul/Eureka/etcd leases for registration, gRP... | std only |
| [`strangler_fig_shadow_traffic`](strangler_fig_shadow_traffic.rs) | migrating off a legacy service: strangler-fig routing, shadow-traffic diffing, canary analysis with rollback, dual write + backfill | advanced | GitHub's Scientist library (compare old and new code paths), Diffy-style response diffing, canary analysis in Spinnaker/Kayenta and Argo Rollouts,... | serde-json |
| [`idempotency_dedup_leader_fencing_store`](idempotency_dedup_leader_fencing_store.rs) | doing things once: idempotency keys, consumer dedup windows, CAS leader election with fencing, and a fenced resource under chaos | advanced | Stripe-style Idempotency-Key headers, Kafka idempotent producer sequence numbers, IPsec/DTLS anti-replay windows, etcd/ZooKeeper leader election wi... | std only |
