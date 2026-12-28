# What many apps in Python use. It uses libxml2.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install --yes --no-install-recommends openssl python3-onelogin-saml2 \
  && rm -rf /var/lib/apt/lists
COPY judge.py app.py /
CMD ["python3", "-I", "/judge.py"]
