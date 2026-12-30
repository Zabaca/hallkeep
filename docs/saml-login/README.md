# A company's own login, by SAML

Northwind Dental's people sign in at Northwind's own server already: Entra ID, Okta, Google, Keycloak. This page connects that server to Northwind's organization in Hallkeep, so that they come in with what they have.

**New, not audited.** Reading SAML is where login servers have been broken most often. This was tried against the known attacks, and by AI agents that its makers set on breaking it. Nobody from outside has audited it yet. If the server can do OpenID Connect, use that. It is set up in the console, by command or over the API, and an owner turns it on.

| Server | How far this page is tried |
|---|---|
| [Keycloak](#keycloak) 26.8.4, [SimpleSAMLphp](#simplesamlphp) 2.5.6, [authentik](#authentik) 2026.11.1 | Whole sign-ins with a real browser, set up as it stands here (`scripts/test-saml-servers`) |
| [Entra ID](#entra-id), [Okta](#okta), [Google](#google), [AD FS](#ad-fs) | **Nobody has signed in from them yet.** What stands here is from their makers' own pages, and where it is from elsewhere it says so. Read on 2026-12-29 |

Any other server that signs with RSA or ECDSA and SHA-256 can work. Go by [the steps](#the-steps) and by what the try says.

## In the console, or by command

**In the console:** Settings, **Outside logins**, More, **Your company's own server, by SAML**. Give what stands on the button. The page then shows what to put into your server, takes its metadata and says what is in it before anything is saved, and holds the try and the certificates. Steps 2 to 7 below say what to look out for, which is the same.

**By command,** with `theirs.xml` as their metadata:

```sh
hallkeep outside-login add saml --title Northwind           # shows our ID and where answers go
hallkeep outside-login read --file theirs.xml               # saves nothing: is that your server?
hallkeep outside-login set ID --metadata-file theirs.xml
hallkeep outside-login show ID                              # and the page on which to try it
hallkeep outside-login turn-on ID --if-version VERSION      # after a try, as step 7 says; an owner allows it
hallkeep outside-login add-certificate ID new.pem
hallkeep outside-login remove-certificate ID FINGERPRINT --because replaced
```

## The steps

Over the API, they need an admin's key, and [`jq`](https://jqlang.org). The key stays out of the list of running programs this way:

```sh
read -rs HALLKEEP_KEY      # paste the key, and press Enter
logins=https://login.example.com/api/v1/organizations/ORGANIZATION/outside-logins
api() { curl --silent --show-error -H @<(printf 'authorization: Bearer %s' "$HALLKEEP_KEY") -H 'content-type: application/json' "$@"; }
```

`hallkeep organization show` says the id that belongs in place of `ORGANIZATION`.

**1. Add the login.** The title is what people will read on the button.

```sh
api "$logins" -d '{"kind": "saml", "title": "Northwind"}' | jq '{id, our_id: .saml.our_id, return_address}'
```

**2. Tell the other server of Hallkeep.** Most ask for these two, each by names of their own:

| Hallkeep says | It is | Others call it |
|---|---|---|
| `our_id` | What Hallkeep is called there, for this login alone. **Our metadata is at the same address,** for a server that reads it from there or from a file | Entity ID, Identifier, Audience |
| `return_address` | Where answers go | ACS URL, Reply URL, Single sign-on URL |

**3. Set a name ID that never changes.** Hallkeep knows people by it alone. Many servers send the email address as they come. When Robin leaves, and somebody else gets robin@northwind.example, they come in as Robin. So choose an id that the server never gives to a second person. Do this before anybody connects an account: afterwards everybody would be somebody else.

**4. Tell Hallkeep of the other server.** Take its metadata from its own settings, not from a message: whoever has the key to the certificate in it can come in as anybody here who uses the login.

```sh
curl --silent --show-error --fail "THEIR METADATA ADDRESS" > theirs.xml      # or save the file that it gives you
jq -Rs '{text: .}' theirs.xml | api "$logins/metadata" -d @- > theirs.json
jq '{issuer, sign_in_host, certificates: [.certificates[] | {fingerprint, ends_at}]}' theirs.json
```

This saves nothing yet. Look at it: is `sign_in_host` where your people type their password? Then save it, with the `id` from step 1:

```sh
jq '{issuer, saml: {sign_in_address, certificates: [.certificates[].pem]}}' theirs.json | api -X PATCH "$logins/ID" -d @- | jq '.notes // .'
```

`notes` says what is still to be done. An answer without them says why nothing was saved. What the server calls itself (`issuer`) is set once. If it was wrong, add another login and remove this one.

**5. Try it.** `try_address`, which `api "$logins/ID"` shows, is a page for an owner or an admin. They go to the other server and back with an account of their own. A try signs nobody in. It says who came, by which id, and which certificate signed, or what does not fit and who can mend it.

**6. A name and an address,** if you like. Hallkeep takes them from the attributes that you name, as the other server writes them:

```sh
api -X PATCH "$logins/ID" -d '{"saml": {"address_attribute": "mail", "name_attribute": "name"}}'
```

What is changed has to be tried again.

**7. Turn it on.** An owner does this, and is the last who tries it: an admin could have put a certificate of their own there, and tried it with that one. Then read what `saml` has, which the console shows above its button:

| Read | And ask |
|---|---|
| `certificates` | Is each of them your server's? `in_last_try` says `signed` of the one that signed the owner's try, and `same_key` of one with its key. Of `nothing` the try shows nothing: whoever has its key can come in as anybody who is connected. Take it out and try again, or say that it stays |
| `added_by`, `sign_in_set_by`, `people` | Do you know who set each, and when? Their address stands beside the name, since a name is whatever somebody calls themselves. `left_at` says that they left: they may still have the key of a certificate that they added, and whoever has it can come in as anybody who is connected |
| `sign_in_address` | Is this where your people type their password? |
| `last_try.name_is_address` | If it is `true`, the server calls people by their email address (step 3). It is better to change that now. Otherwise you say that an address never goes to somebody else, or that you take them out here first |

In the console the owner ticks these and presses the button. Nothing is ticked beforehand. With a key it only asks, and an owner reads the same list and says yes on the page that the answer names:

```sh
api "$logins/ID" > login.json
jq '.saml | {sign_in_address, sign_in_set_by, last_try, certificates, people}' login.json
api -X POST "$logins/ID/turn-on" -H "if-match: \"$(jq .version login.json)\"" -d '{}' | jq .
```

Send the last line as it is. Where there is something to say first, the answer is a refusal that names it, and nothing is turned on. Weigh it before you say it, and an agent asks a person:

| Refused with | It means | What to do |
|---|---|---|
| `outside_login_certificate_doubted` | A certificate did not sign the last try, so nothing shows that it is your server's | Compare it with the fingerprint that your server shows. If it is the same, name it in `kept_certificates`. Otherwise take it out |
| `outside_login_names_are_addresses` | Your server calls people by their email address. When Robin leaves and somebody else gets the address, they come in as Robin, with all that Robin may do | Have the server send an id that never changes (step 3). If it cannot, somebody has to make sure that no address ever goes to a second person, or end Robin here before it does. If that is so, `"names_are_addresses": true` says it |

**Hallkeep asks this only of what looks like an email address.** A name such as `NORTHWIND\robin` can go to somebody else in the same way, and nobody asks about it. The page after the try shows by which name somebody is known: look at it there.

The sign-in rules may not ask for a second step while such a login is on, since nobody who comes by it is asked for one.

## What holds for every server

- **Our requests are not signed.** Where the server demands it, turn that off for Hallkeep. An answer goes only to the address that was set there.
- **Encrypted answers are refused.** Turn encryption off for Hallkeep. The answer goes through the person's own browser, over https.
- **The assertion or the whole answer has to be signed,** with SHA-256 or better. Either is enough. SHA-1 is refused.
- **People begin at Hallkeep.** Whoever clicks a tile on the other server's own page reads "One more step", goes on from there, and is in without typing anything again. An answer that nobody asked for signs nobody in, since anybody could have sent it.
- **How long somebody stays signed in is for Hallkeep's rules to say.** What the other server says of it (`SessionNotOnOrAfter`) is passed over.
- **A new certificate** has to be here before the server signs with it, beside the old one: see below.

## When the server gets a new certificate

Sixty days before the last certificate ends, Home says so. Sign-ins go on after that day: what counts is whether you still trust the certificate.

**1. Give Hallkeep the new one beside the old one.** Read their metadata into `theirs.json` as in step 4. **What you save is the whole list:** the metadata can name the new certificate alone, and the server signs with the old one until it changes over. So send both, those that are here by their fingerprints:

```sh
api "$logins/ID" > login.json
jq --slurpfile login login.json '{saml: {certificates: ([$login[0].saml.certificates[].fingerprint] + [.certificates[].pem])}}' theirs.json | api -X PATCH "$logins/ID" -H "if-match: \"$(jq .version login.json)\"" -d @- | jq '.notes // .'
```

`if-match` says which list you read. If somebody changed it since, nothing is saved: read it again. Nobody is signed out by it. While people sign in by the login, or somebody is connected to it, this is an owner's word. With a key the answer is `waits_for_approval`, and an owner says yes on Home. Nobody can try the new certificate before the server uses it, so compare its fingerprint with the one that the server shows.

**2. Have the server sign with the new one,** and sign in once. `last_signed_at` of the new one then has a time.

**3. Take the old one away,** and say why:

```sh
api "$logins/ID" > login.json
jq '{saml: {certificates: [.saml.certificates[].fingerprint | select(. != "THE OLD FINGERPRINT")], taken_because: "replaced"}}' login.json | api -X PATCH "$logins/ID" -H "if-match: \"$(jq .version login.json)\"" -d @- | jq '.notes // .'
```

| `taken_because` | What it does |
|---|---|
| `replaced` | The server uses another one now. Nobody is signed out. Nothing that the old one signs counts from then on |
| `key_may_be_known` | Somebody else may have its key. Every certificate with that key goes, and everybody who came in by the login signs in again. **Apps are told nothing: somebody who is in one stays there until it asks again.** Then look at `api "$logins/ID/let-in"`: whom it let in, and which agents go on. Whoever had the key may have come in as any of them, so end their sessions in the apps themselves |

**If the key was stolen and the owners have no other way in,** both are refused, taking its certificate away and turning the login off, for as long as nobody has come in by the server's other certificate: no owner would be left who can sign in. One sign-in by the other certificate opens it. Where the server cannot do that at once, whoever is at the machine gives an owner another way in with `hallkeep recover-owner --organization NAME`. So have each owner add a passkey before you need it.

**If the server itself may have been broken into,** turn the login off first (`api -X POST "$logins/ID/turn-off" -d '{}'`), and look into it then.

## Entra ID

Nobody has signed in from it yet.

1. Entra admin center, **Enterprise apps**, a new application of your own that is not in the gallery. In it **Single sign-on**, **SAML**.
2. **Basic SAML Configuration**: `our_id` is the **Identifier (Entity ID)**, `return_address` the **Reply URL (Assertion Consumer Service URL)**. Leave the **Sign on URL** empty.
3. **Attributes & Claims**, the name identifier: as it comes it is the user principal name, which looks like an address and can change. Set its source to `user.objectid`, and the format to **Persistent**.
4. **SAML Certificates**, **App Federation Metadata Url**: this is their metadata. **It ends in `?appid=` and the app's id. The one without is the whole directory's:** each app signs with a certificate of its own, and the directory's has others in it. The try would say that the answer is not signed as needed.
5. Give people or groups the app under **Users and groups**.

The address comes as `http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress`. The attribute that ends in `/name` is the user principal name again; for a person's name add a claim with `user.displayname`.

Entra ID gives such an app a certificate for three years, and writes to the address in the same place 60, 30 and 7 days before its end. **Make the next one while the old one is still good.** Once the old one has ended, Entra ID signs with a new one as soon as it is made, active or not.

## Okta

Nobody has signed in from it yet.

1. **Applications**, **Create App Integration**, **SAML 2.0**.
2. `return_address` is the **Single sign-on URL**, `our_id` the **Audience URI (SP Entity ID)**.
3. **Name ID format**: persistent. **Application username** is what is sent as the name, and as it comes that is the Okta username, most often an address. Under **Custom**, `user.getInternalProperty("id")` is Okta's own id of the person. This expression is from Okta's support pages and forum, not from its manual, so look at what the try says.
4. **Assertion Encryption** off, **Signed Requests** off.
5. **Attribute Statements**: `mail` with `user.email`, `name` with `user.displayName`.
6. Assign people to the app. On its tab **Sign On**, under **SAML Signing Certificates**, is its metadata.

## Google

Nobody has signed in from it yet.

1. Admin console, **Apps**, **Web and mobile apps**, **Add custom SAML app**. It wants a super administrator.
2. **Download metadata** there. It is a file, so step 4 begins with it.
3. `return_address` is the **ACS URL**, `our_id` the **Entity ID**. Leave the **Start URL** empty. **Signed response** can stay off.
4. **Name ID** is the primary email as it comes. Google shows no id of its own here. Make a custom attribute, fill it for everybody with a number that nobody else ever gets, such as one for each employee, and choose that, with the format **PERSISTENT**. (That it can be chosen is from another maker's guide.) If you stay with the address, the try says what that costs.
5. Map **Primary email** to `mail`, and turn the app on for your people. Google says that this can take up to 24 hours.

## Keycloak

1. **Clients**, **Import client**, with our metadata as the file: save what is at `our_id`.
2. In the new client, tab **Keys**: turn **Client signature required** off. Keycloak turns it on for whatever is imported, though our metadata says that we do not sign. While it is on, people read "Invalid requester" there.
3. **Name ID format** is `persistent` after the import, and the ids begin with `G-`. A client made by hand has `username`, which can be given to somebody else.
4. **Realm settings**, **Endpoints**, **SAML 2.0 Identity Provider Metadata** is its metadata.
5. For an address and a name: tab **Client scopes**, the client's own scope, a mapper of the type **User Property** for each: `email` as `mail`, `firstName` or what you use as `name`.

A new key of the realm signs at once when its priority is the highest. Add it with a lower one, give Hallkeep both certificates, and raise it then.

## SimpleSAMLphp

It has to be an identity provider already, by its own guide.

1. Put our metadata where it finds the apps that it knows. As a file that is a line in `config.php`: `'metadata.sources' => [['type' => 'flatfile'], ['type' => 'xml', 'file' => '/path/hallkeep.xml']]`.
2. As it comes, it has another name for everybody at each sign-in, also where our metadata asks for one that stays, and the try says so. In `saml20-idp-hosted.php`, with an attribute that never goes to somebody else:

   ```php
   'NameIDFormat' => 'urn:oasis:names:tc:SAML:2.0:nameid-format:persistent',
   'authproc' => [1 => ['class' => 'saml:PersistentNameID', 'identifyingAttribute' => 'uid']],
   ```

   It makes the name from this attribute and its own `secretsalt`. With another salt everybody is somebody else.
3. Its metadata is at `/simplesaml/module.php/saml/idp/metadata`.

Its attributes come under the names that they have there, such as `mail` and `displayName`.

## authentik

1. A provider of the kind **SAML Provider from Metadata**, with our metadata as the file, and an application for it. The name ID is then a persistent one, and nothing else has to be set.
2. Its metadata is on the provider's page. **It names the host that you asked at,** so open authentik at its public address, with https.
3. The address comes as `http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress`, the name as the same with `/name` at its end.

Its three ways of signing (**Sign assertions**, **Sign responses**, both) all work.

## AD FS

Nobody has signed in from it yet.

1. **AD FS Management**, **Relying Party Trusts**, **Add Relying Party Trust**, **Claims aware**. Import our metadata from its address or a file, or enter the two by hand: `return_address` as the **Relying party SAML 2.0 SSO service URL**, `our_id` as the identifier. Give no token encryption certificate.
2. It sends no name ID until a rule says which. **Edit Claim Issuance Policy**, **Add Rule**, **Transform an Incoming Claim**: from **Primary SID** to **Name ID**, with **Persistent Identifier** as the outgoing name ID format, all values passed through. (The rule's kind and place are from Microsoft's page. That these two fit together is not.)
3. Its metadata is at `/FederationMetadata/2007-06/FederationMetadata.xml`.

**AD FS makes itself a new certificate as the old one nears its end,** and signs with it some days later, unless `AutoCertificateRollover` is off. `Get-AdfsProperties` shows both times. Hallkeep does not read the metadata again by itself, so somebody has to bring the new certificate here in between.

## When it does not work

Nothing came back, and their server shows a page that says no: it does not know Hallkeep under this id. Compare `our_id` there, letter for letter. Everything else the try says itself:

| It says | Most often |
|---|---|
| Not signed as Hallkeep needs it | The server signs with a certificate that is not here: it has a new one, or with Entra ID the metadata was the directory's |
| Something else at every sign-in | The name ID is `transient` |
| Encrypted | It was given a certificate to encrypt for |
| For another app, or another address | `our_id` or `return_address` was not copied whole |
| From another server | The `issuer` here is not what the server calls itself now |
| Too old, or counts only from later | One of the two clocks is wrong |
