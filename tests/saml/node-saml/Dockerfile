# What many apps in JavaScript use. It reads XML without libxml2, so it does not share its mistakes.
FROM node:24-alpine@sha256:deb5d6677935319519001805859a80efb24b45a7e9e291f574809f3b938eba6f
WORKDIR /judge
COPY package.json package-lock.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY judge.mjs ./
CMD ["node", "judge.mjs"]
