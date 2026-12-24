# Hallkeep

A login server: it knows who people are, signs them in, and tells apps who they are. It serves a company's own people (company login) and the customers of apps a company builds (app login).

## Language

### Who

**Person**:
A human who signs in. One person is one record however many organizations they belong to.
_Avoid_: User, account, identity

**Organization**:
The boundary everything belongs to: its members, apps, rules and look. For company login it is the company; for app login it is a business that uses the app.
_Avoid_: Tenant, realm, workspace, company (for the record)

**Membership**:
A person's place in one organization, holding their roles there. Ending it ends their access through that organization and leaves the person's other memberships alone.
_Avoid_: Account, seat

**Group**:
A named set of an organization's members, used to grant access to several people at once.
_Avoid_: Team, department

**Role**:
What a member may do, inside Hallkeep or inside one app.
_Avoid_: Permission (one thing a role allows)

**Admin**:
A member whose role lets them change their organization's settings, members and apps.

**Operator**:
Whoever runs the installation: its machine, database and updates. An operator need not belong to any organization in it.
_Avoid_: Admin, superuser

**Installation**:
One running Hallkeep with its database, holding one or more organizations.
_Avoid_: Instance, server (for the whole)

### What people sign in to

**App**:
Anything a person signs in to through Hallkeep, bought or built.
_Avoid_: Client (OAuth's word), service provider or SP (SAML's words), application, service

**Connection**:
How an app and Hallkeep talk about a sign-in. It is one of **OIDC**, **SAML** or a **front check**.
_Avoid_: Provider, integration

**Front check**:
The connection for an app with no login of its own: a proxy asks Hallkeep about each request before the app sees it.
_Avoid_: Forward auth, proxy provider, outpost

**Access**:
Whether a member may sign in to an app, granted to them directly or through a group.
_Avoid_: Assignment, binding, policy

### Signing in

**Company login**:
The use in which an admin adds the people, who are the company's own, and they sign in to the apps the company uses.
_Avoid_: Workforce identity

**App login**:
The use in which a developer's app sends its own customers to sign up and sign in.
_Avoid_: CIAM, customer identity

**Sign-in**:
One act of proving who you are, from the first screen to a session or a refusal.
_Avoid_: Login (for the act), authentication flow

**Sign-in method**:
A way to prove who you are: a passkey, a password with a second step, an emailed code, or an outside login.
_Avoid_: Factor, authenticator, credential

**Outside login**:
Another login server whose word Hallkeep takes for who a person is, such as a customer's own company login.
_Avoid_: Identity provider or IdP, upstream, source, social login

**Session**:
A person's signed-in state with Hallkeep in one browser. An app keeps a session of its own, which can outlast it.
_Avoid_: Token

### Joining and leaving

**Invitation**:
An admin's offer of a membership, which becomes one when the person accepts.

**Offboarding**:
The one action that ends a membership, the sessions that rest on it, and, where an app has provisioning, the person's account in that app. It reports each app where something is left to do by hand.
_Avoid_: Deactivation, deletion

**Provisioning**:
Creating, changing and removing people's accounts inside an app from Hallkeep, before or without a sign-in. SCIM is the standard for it.
_Avoid_: Sync

**App account**:
The record an app keeps of a person on its own side. It is the app's, and it can outlive the person's access.
_Avoid_: Account (alone)

### Running it

**Console**:
The pages where admins run their organization.
_Avoid_: Admin UI, dashboard

**Audit log**:
The record of what changed and who signed in or was refused, with who did it and when.
_Avoid_: Events, history
