# Run inside authentik ("ak shell") after LOGIN, NAME and ADMIN: whoever that is changes their own name and
# language on the page that authentik has for it. With an ADMIN, that one does it while acting as them.
from authentik.core.models import User
from authentik.root.middleware import SessionMiddleware
from django.test import Client

person = User.objects.get(username=LOGIN)
signs_in = User.objects.get(username=ADMIN) if ADMIN else person
client = Client(HTTP_HOST="authentik.example.com")
client.force_login(signs_in)
client.cookies["authentik_session"] = SessionMiddleware.encode_session(client.session.session_key, signs_in)
said = b""
if ADMIN:
    begins = f"/api/v3/core/users/{person.pk}/impersonate/"
    said = client.post(begins, {"reason": "to help"}, content_type="application/json").content
page = "/api/v3/flows/executor/default-user-settings-flow/?query="
asked = client.get(page, follow=True).json()
answers = {field["field_key"]: field.get("initial_value") or "" for field in asked.get("fields", [])}
answers |= {"component": asked["component"], "name": NAME, "attributes.settings.locale": "de"}
answer = client.post(page, answers, content_type="application/json", follow=True)
person.refresh_from_db()
print("RENAMED" if person.name == NAME else f"{said} {asked} {answer.content}")
