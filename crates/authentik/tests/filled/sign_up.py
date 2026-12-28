# Run inside authentik ("ak shell") after LOGIN: a page where anybody makes themselves somebody there, as its own
# examples have it, with one of their attributes, and then somebody who does.
from authentik.core.models import User
from authentik.flows.models import Flow, FlowDesignation, FlowStageBinding
from authentik.stages.prompt.models import FieldTypes, Prompt, PromptStage
from authentik.stages.user_login.models import UserLoginStage
from authentik.stages.user_write.models import UserCreationMode, UserWriteStage
from django.test import Client

flow = Flow.objects.create(name="Sign up", slug="sign-up", title="Sign up", designation=FlowDesignation.ENROLLMENT)
asks = PromptStage.objects.create(name="sign-up-asks")
fields = {
    "username": FieldTypes.TEXT, "name": FieldTypes.TEXT, "email": FieldTypes.EMAIL, "password": FieldTypes.PASSWORD,
    "attributes.upn": FieldTypes.TEXT,
}
for order, (key, kind) in enumerate(fields.items()):
    asks.fields.add(Prompt.objects.create(
        name=f"sign-up-{key}", field_key=key, label=key, type=kind, required=True, order=order,
    ))
writes = UserWriteStage.objects.create(
    name="sign-up-writes", user_creation_mode=UserCreationMode.ALWAYS_CREATE,
)
signs_in = UserLoginStage.objects.create(name="sign-up-signs-in")
for order, stage in enumerate([asks, writes, signs_in]):
    FlowStageBinding.objects.create(target=flow, stage=stage, order=order)

client = Client(HTTP_HOST="authentik.example.com")
page = "/api/v3/flows/executor/sign-up/?query="
asked = client.get(page, follow=True).json()
answers = {
    "component": asked["component"], "username": LOGIN, "name": "Signed Up", "email": f"{LOGIN}@example.com",
    "password": "a-long-one-of-their-own", "attributes.upn": f"{LOGIN}@corp",
}
answer = client.post(page, answers, content_type="application/json")
# Each stage leads to the same address again, which the client takes for a circle.
for _ in range(6):
    if answer.status_code == 302:
        answer = client.get(answer.url)
person = User.objects.filter(username=LOGIN).first()
print(f"SIGNED UP {person.pk}" if person else f"{asked} {answer.content}")
