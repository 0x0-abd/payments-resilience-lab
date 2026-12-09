#!/usr/bin/env bash
# Backup storage: SeaweedFS (an S3-compatible object store) in a Docker
# container OUTSIDE the k3d cluster, so deleting the cluster leaves the
# backups intact.
#
#   make backup-store      (safe to rerun: creates only what's missing)
#
# What it sets up:
#   container  payments-backup-store  172.29.0.250 on Docker network payments-lab
#   volume     payments-backup-data   where the objects live
#   buckets    postgres, velero, vault: versioning + Object Lock, COMPLIANCE
#              mode, 7 days: no one can delete or overwrite an object for
#              7 days, not even with the admin key
#   keys       .secrets/backup-store/keys.json (gitignored, yours only): one
#              S3 identity per bucket, plus `admin` for creating buckets
#
# The cluster reaches it as http://s3.backup-store.svc:8333 (Terraform,
# backup.tf). Design: docs/notes/Decisions/Backup and DR design.md
# Mapped to DORA Art. 12 (backup policies, separate and protected backups)
# and PCI-DSS Req 12.10.1 (recovery capability).
#
# LAB ONLY: plain HTTP on a local Docker network, and whoever controls
# Docker can delete the volume. Production: S3 Object Lock in another AWS
# account and region (see infra/aws).
set -euo pipefail

NET=${BACKUP_NET:-payments-lab}
IP=${BACKUP_STORE_IP:-172.29.0.250}
NAME=payments-backup-store
VOLUME=payments-backup-data
IMAGE=chrislusf/seaweedfs:4.57@sha256:ac75168c58bd25cb9a01ae7e41647373c53a20894ed5696f3aa2d17f12a29e6f
AWS_IMAGE=amazon/aws-cli:2.43.5@sha256:3919b7efc68a94246b3b602a2dfb80ebfe4335374bce8132ba2f5fea6892e184
DIR=.secrets/backup-store
KEYS=$DIR/keys.json
BUCKETS=(postgres velero vault)
LOCK_DAYS=7     # Velero and Barman keep 14 days, so expiry never meets a locked object

docker network inspect "$NET" >/dev/null 2>&1 \
  || { echo "Docker network $NET is missing: run 'make network' first"; exit 1; }

# 1. Keys: random, generated once. Access key = identity name.
mkdir -p "$DIR/config"
chmod 700 .secrets "$DIR"
if [ ! -f "$KEYS" ]; then
  echo "Generating S3 keys into $KEYS"
  (umask 077; jq -n --arg a "$(openssl rand -hex 20)" --arg p "$(openssl rand -hex 20)" \
     --arg v "$(openssl rand -hex 20)" --arg t "$(openssl rand -hex 20)" \
     '{admin: $a, postgres: $p, velero: $v, vault: $t}' > "$KEYS")
fi

# 2. SeaweedFS's identity file: each identity may use only its own bucket.
#    Mounted as a directory: replacing a bind-mounted *file* breaks restarts
#    on Docker Desktop.
(umask 077; jq --argjson b "$(printf '%s\n' "${BUCKETS[@]}" | jq -R . | jq -s .)" '
  . as $k | {identities: (
    [{name: "admin", credentials: [{accessKey: "admin", secretKey: $k.admin}],
      actions: ["Admin", "Read", "Write", "List", "Tagging"]}] +
    [$b[] as $n | {name: $n, credentials: [{accessKey: $n, secretKey: $k[$n]}],
      actions: ["Read:\($n)", "Write:\($n)", "List:\($n)", "Tagging:\($n)"]}])}' \
  "$KEYS" > "$DIR/config/s3.json")
# The container runs as SeaweedFS's own user (uid 1000), which must read it.
chmod 755 "$DIR/config"; chmod 644 "$DIR/config/s3.json"

# 3. The container. Hardened: non-root, read-only filesystem except its
#    data volume, no Linux capabilities, memory capped. Its internal servers
#    (master, volume, filer) listen on 127.0.0.1 inside the container; only
#    the S3 API (8333, and its gRPC port 18333) is on the network. Nothing
#    is published on the laptop's ports.
if [ "$(docker inspect -f '{{.State.Running}}' "$NAME" 2>/dev/null)" != true ]; then
  docker rm "$NAME" >/dev/null 2>&1 || true
  echo "Starting $NAME on $NET ($IP)"
  docker run -d --name "$NAME" --restart unless-stopped \
    --network "$NET" --ip "$IP" \
    --user 1000:1000 --read-only --tmpfs /tmp --cap-drop ALL \
    --security-opt no-new-privileges --memory 512m \
    -v "$VOLUME:/data" -v "$PWD/$DIR/config:/etc/seaweedfs:ro" \
    "$IMAGE" server -dir=/data \
      -ip=127.0.0.1 -ip.bind=127.0.0.1 \
      -s3 -s3.port=8333 -s3.ip.bind=0.0.0.0 -s3.config=/etc/seaweedfs/s3.json \
      -s3.port.iceberg=0 -s3.port.lance=0 -s3.autoCreateBucket=false \
      -volume.max=0 -master.volumeSizeLimitMB=256 >/dev/null
fi

# aws IDENTITY ARGS... → the AWS CLI, on the same network, as that identity.
aws() {
  local who=$1; shift
  docker run --rm -i --network "$NET" -e AWS_ACCESS_KEY_ID="$who" \
    -e AWS_SECRET_ACCESS_KEY="$(jq -r --arg w "$who" '.[$w]' "$KEYS")" \
    -e AWS_DEFAULT_REGION=us-east-1 "$AWS_IMAGE" --endpoint-url "http://$IP:8333" "$@"
}

echo "Waiting for the S3 API..."
for _ in $(seq 30); do aws admin s3api list-buckets >/dev/null 2>&1 && break; sleep 2; done
aws admin s3api list-buckets >/dev/null

# 4. Buckets. Object Lock can only be switched on when a bucket is created
#    (it turns versioning on too); the default retention then applies to
#    every new object.
for b in "${BUCKETS[@]}"; do
  if ! aws admin s3api head-bucket --bucket "$b" >/dev/null 2>&1; then
    echo "Creating bucket $b (Object Lock)"
    aws admin s3api create-bucket --bucket "$b" --object-lock-enabled-for-bucket >/dev/null
  fi
  aws admin s3api put-object-lock-configuration --bucket "$b" --object-lock-configuration \
    "{\"ObjectLockEnabled\":\"Enabled\",\"Rule\":{\"DefaultRetention\":{\"Mode\":\"COMPLIANCE\",\"Days\":$LOCK_DAYS}}}"
  rule=$(aws admin s3api get-object-lock-configuration --bucket "$b" \
    --query 'ObjectLockConfiguration.Rule.DefaultRetention.[Mode,Days]' --output text)
  printf '  bucket %-9s locked: %s\n' "$b" "$rule"
done
echo "Backup store ready: http://$IP:8333 (keys in $KEYS)"
