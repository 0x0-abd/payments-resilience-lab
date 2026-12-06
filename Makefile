# Run `make help` for the list of targets.

IMAGE ?= payments-api
# Images are tagged with the git commit, never `latest`, so every running pod
# maps to an exact commit. Uncommitted or untracked files under app/ add `-dirty`.
TAG   ?= $(shell git rev-parse --short HEAD)$(shell [ -z "$$(git status --porcelain -- app)" ] || echo -dirty)

.PHONY: help test build run

help: ## List targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-8s %s\n", $$1, $$2}'

test: ## Format check, lint and tests for the API
	cd app && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

build: ## Build the API image, tagged with the git commit
	docker build -t $(IMAGE):$(TAG) app
	@echo "built $(IMAGE):$(TAG)"

# --stop-timeout: how long `docker stop` waits after SIGTERM before SIGKILL.
# Docker's default here is ~3 s, shorter than our 5 s drain, so set it to the
# same 30 s Kubernetes gives a pod (terminationGracePeriodSeconds).
run: build ## Run the image locally on port 8080 (Ctrl-C stops it)
	docker run --rm -it -p 8080:8080 --stop-timeout 30 --name payments-api $(IMAGE):$(TAG)
