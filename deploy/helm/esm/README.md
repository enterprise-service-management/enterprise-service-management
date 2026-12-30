# ESM Sovereign Helm Chart

Reference Kubernetes Helm chart deploying the Rust API service and SvelteKit BFF UI with:
- Non-root, read-only root filesystems, dropped Linux capabilities, and `RuntimeDefault` seccomp profiles
- `NetworkPolicy` restricting API service ingress to the UI BFF pods by default (bearing tokens never reach the browser)
- External `Secret` references for `DATABASE_URL`, `ESM_SECRET_KEY`, and `ESM_OIDC_CLIENT_SECRET` (no secrets in `values.yaml`)
- Native `/_health/live`, `/_health/ready`, and `/_health/startup` probes

> **Status**: Not yet tested with `helm lint` or on a live Kubernetes cluster. Container images are not published yet; build and push both images from the repository `Containerfile`s to your private sovereign registry before installing.
