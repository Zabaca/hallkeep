# Run inside authentik ("ak shell") after LOGIN and NAME: whoever that is changes their own name on the page that
# authentik has for it.
from authentik.core.models import User
from authentik.root.middleware import SessionMiddleware
from django.test import Client

person = User.objects.get(username=LOGIN)
client = Client(HTTP_HOST="authentik.example.com")
client.force_login(person)
client.cookies["authentik_session"] = SessionMiddleware.encode_session(client.session.session_key, person)
page = "/api/v3/flows/executor/default-user-settings-flow/?query="
asked = client.get(page, follow=True).json()
answers = {field["field_key"]: field.get("initial_value") or "" for field in asked.get("fields", [])}
answers |= {"component": asked["component"], "name": NAME}
answer = client.post(page, answers, content_type="application/json", follow=True)
person.refresh_from_db()
print("RENAMED" if person.name == NAME else f"{asked} {answer.content}")
