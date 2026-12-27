# Run inside authentik ("ak shell"): signs each person in and sends them to its own sign-in page for each app
# that is connected by OpenID Connect. Whoever comes back with a code got in. Its flows and the grants of an app
# are judged there, and its API says nothing of them.
import json

from authentik.core.models import User
from authentik.providers.oauth2.models import OAuth2Provider
from authentik.root.middleware import SessionMiddleware
from django.test import Client

apps = []
for provider in OAuth2Provider.objects.exclude(application=None).filter(proxyprovider=None):
    back = next(uri.url for uri in provider.redirect_uris if uri.matching_mode == "strict")
    apps.append((provider.application.slug, provider.client_id, back))
opens = {slug: [] for slug, _, _ in apps}
for person in User.objects.filter(type__in=["internal", "external"], is_active=True):
    client = Client(HTTP_HOST="authentik.example.com")
    client.force_login(person)
    session = SessionMiddleware.encode_session(client.session.session_key, person)
    client.cookies["authentik_session"] = session
    for slug, client_id, back in apps:
        asked = {"client_id": client_id, "response_type": "code", "scope": "openid", "redirect_uri": back, "state": "x"}
        answer = client.get("/application/o/authorize/", asked)
        to = answer.headers.get("Location", "")
        if to.startswith(back + "?") and "code=" in to:
            opens[slug].append(person.pk)
print("OPENS " + json.dumps(opens))
