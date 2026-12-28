# SimpleSAMLphp as an app that people sign in to, set up as its own guide for service providers says. The
# project publishes no image, so this is its own release, by what is in it.
FROM php:8.4-apache@sha256:1811802e779f3f1926156ff8d1b299437cc161cd8272c2db0144bb79273fcff9
ARG VERSION=2.5.6 SHA256=c367b833ec0a3a50c20e596f23b9a5510f4531c114326c9fa22d6ed44a7d1dae
RUN curl --silent --show-error --fail --location --retry 3 --output /tmp/it.tgz \
    "https://github.com/simplesamlphp/simplesamlphp/releases/download/v$VERSION/simplesamlphp-$VERSION-slim.tar.gz" \
  && echo "$SHA256  /tmp/it.tgz" | sha256sum --check --quiet \
  && mkdir /srv/simplesamlphp && tar -xzf /tmp/it.tgz -C /srv/simplesamlphp --strip-components 1 && rm /tmp/it.tgz \
  && mkdir -p /var/cache/simplesamlphp && chown www-data /var/cache/simplesamlphp \
  && echo 'Alias /simplesaml /srv/simplesamlphp/public\n<Directory /srv/simplesamlphp/public>\nRequire all granted\n</Directory>' \
    >/etc/apache2/conf-enabled/simplesaml.conf
COPY config.php authsources.php /srv/simplesamlphp/config/
COPY index.php /var/www/html/
COPY fetch /
