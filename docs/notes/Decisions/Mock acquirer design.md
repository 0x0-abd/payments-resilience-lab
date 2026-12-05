---
status: open
decide-by: Phase 6
decided:
---

# Mock acquirer design

**Question:** Separate small Rust service, or something simpler?

**Needs:** configurable latency, configurable error rate, a record of authorizations the reconciliation job can query.

**Options**
- Small second Rust `axum` service (shares tooling and image pipeline)
- Something simpler (e.g. a mock server tool with scripted responses)

**Decision:**

**Why:**
