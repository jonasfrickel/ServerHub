# Test SSH server for ServerHub integration tests. NOT for production use.
FROM debian:trixie-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends openssh-server procps \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /run/sshd \
    && useradd -m -s /bin/bash pwuser \
    && useradd -m -s /bin/bash keyuser \
    && useradd -m -s /bin/bash ppuser

COPY sshd_config /etc/ssh/sshd_config
COPY entrypoint.sh /entrypoint.sh
COPY bin/ /usr/local/bin/
COPY --from=fixtures . /opt/fixtures/
RUN chmod 0755 /entrypoint.sh /usr/local/bin/*

EXPOSE 22
ENTRYPOINT ["/entrypoint.sh"]
