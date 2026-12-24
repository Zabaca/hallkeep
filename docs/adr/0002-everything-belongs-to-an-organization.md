# 2. Everything belongs to an organization, and a person can belong to several

Status: accepted, 2026-12-23

## Context

A company running its own login has one organization and could do without the idea. App login cannot: each business using an app needs its people, rules and look kept apart from the others'. Adding that boundary to a finished server means revisiting every table and every query, and one missed query shows one customer's people to another.

## Decision

Memberships, groups, apps, access, rules and look belong to exactly one organization from the first table on. A company running Hallkeep for itself is an installation with one organization. A person is the exception: they are one record in the installation, and belong to organizations through memberships, each with its own roles.

## Consequences

- Every query for something an organization owns names the organization, and tests prove that one cannot read or change another's.
- Someone who consults for two companies in an installation signs in once and has different roles in each. Offboarding them from one leaves the other alone.
- An organization's admin sees and ends memberships. They cannot delete a person who has others, nor learn that those exist.
- An installation with one organization never shows the idea on screen until a second one is made.

## Alternatives considered

- **People inside organizations**, as Keycloak's realms do it: the walls are simpler, and a person in two of them is two people with two passkeys.
- **One installation per organization**: the strongest wall, at the cost of a program and a database for each customer of an app.
