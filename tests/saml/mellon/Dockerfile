# An Apache whose pages mod_auth_mellon guards, with Debian's packages. Its key and its metadata are made by
# the command that comes with it.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update \
  && apt-get install --yes --no-install-recommends apache2 ca-certificates curl libapache2-mod-auth-mellon openssl \
  && rm -rf /var/lib/apt/lists \
  && a2enmod --quiet auth_mellon cgid headers \
  && a2dissite --quiet 000-default \
  && ln -sf /dev/stderr /var/log/apache2/error.log
COPY app.conf /etc/apache2/sites-enabled/
COPY who /usr/lib/cgi-bin/
COPY start fetch names /
CMD ["/start"]
