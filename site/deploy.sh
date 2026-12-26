#!/bin/bash
# Puts the website on its server, in a small container of its own:
#   BROWAI_SITE=user@server site/deploy.sh
#
# It listens on 127.0.0.1:47319 there. The web server in front needs this, once:
#
#   browai.okymi.org {
#       header Strict-Transport-Security "max-age=31536000"
#       reverse_proxy 127.0.0.1:47319 {
#           lb_try_duration 10s
#       }
#   }
set -euo pipefail
cd "$(dirname "$0")"

server=${BROWAI_SITE:?say where the site goes, such as BROWAI_SITE=user@server}
folder=browai-site # below the home folder there
# shellcheck disable=SC2029 # the name of the folder is known here, not there
tar --create --gzip --owner=0 --group=0 --mode=u=rwX,go=rX Caddyfile public |
  ssh "$server" "rm -rf $folder.new && mkdir $folder.new && tar -xz -C $folder.new && rm -rf $folder && mv $folder.new $folder"

# shellcheck disable=SC2029
ssh "$server" "FOLDER=\$PWD/$folder bash -s" << 'THERE'
set -euo pipefail
sudo docker rm --force browai-site > /dev/null 2>&1 || true
sudo docker run --detach --name browai-site --restart unless-stopped \
  --publish 127.0.0.1:47319:8080 --volume "$FOLDER:/site:ro" \
  --user 65534:65534 --read-only --cap-drop ALL --cap-add NET_BIND_SERVICE \
  --security-opt no-new-privileges --memory 128m \
  --env XDG_CONFIG_HOME=/tmp --env XDG_DATA_HOME=/tmp --tmpfs /tmp \
  caddy:2-alpine caddy run --config /site/Caddyfile --adapter caddyfile > /dev/null
for _ in {1..20}; do
  curl -fsS --output /dev/null http://127.0.0.1:47319/ 2> /dev/null && echo "The site answers." && exit
  sleep 0.5
done
sudo docker logs --tail 20 browai-site >&2
exit 1
THERE
