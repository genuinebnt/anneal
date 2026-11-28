# Chapter `microservices`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`transactional_outbox_inbox_sqlite`](../../examples/microservices/transactional_outbox_inbox_sqlite.rs) | intermediate | transactional OUTBOX + INBOX on SQLite: atomic state+event, leased relays, idempotent consumers, crash injection |
| 2 | [`api_gateway_service_discovery`](../../examples/microservices/api_gateway_service_discovery.rs) | advanced | API gateway and service discovery: routing, TTL registry, load balancing, circuit breaker, bulkhead, retry budget, deadlines, hedging |
| 3 | [`idempotency_dedup_leader_fencing_store`](../../examples/microservices/idempotency_dedup_leader_fencing_store.rs) | advanced | doing things once: idempotency keys, consumer dedup windows, CAS leader election with fencing, and a fenced resource under chaos |
| 4 | [`strangler_fig_shadow_traffic`](../../examples/microservices/strangler_fig_shadow_traffic.rs) | advanced | migrating off a legacy service: strangler-fig routing, shadow-traffic diffing, canary analysis with rollback, dual write + backfill |
