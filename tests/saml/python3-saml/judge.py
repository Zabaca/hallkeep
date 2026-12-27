"""An app that is as strict as python3-saml can be. It takes every answer and reads what went in, and
takes no altered copy and none for another certificate."""

import base64
import json
from importlib.metadata import version
from pathlib import Path

from onelogin.saml2.idp_metadata_parser import OneLogin_Saml2_IdPMetadataParser
from onelogin.saml2.response import OneLogin_Saml2_Response
from onelogin.saml2.settings import OneLogin_Saml2_Settings

DOCUMENTS = Path("/documents")
about = json.loads((DOCUMENTS / "cases.json").read_text())
own, another = ((DOCUMENTS / name).read_text() for name in ("certificate.pem", "another.pem"))
REQUEST = {"https": "on", "http_host": "wiki.example.com", "script_name": "/saml/acs"}


def body(pem):
    return "".join(line for line in pem.splitlines() if not line.startswith("-----"))


def settings(case, certificate):
    return OneLogin_Saml2_Settings(
        {
            "strict": True,
            "sp": {
                "entityId": about["app"],
                "assertionConsumerService": {"url": about["address"]},
            },
            "idp": {
                "entityId": about["issuer"],
                "singleSignOnService": {"url": about["sign_in"]},
                "x509cert": body(certificate),
            },
            "security": {
                "wantMessagesSigned": case["answer"],
                "wantAssertionsSigned": case["assertion"],
                "wantNameId": True,
                "wantXMLValidation": True,
                "wantAttributeStatement": bool(case.get("said")),
                "rejectDeprecatedAlgorithm": True,
            },
        }
    )


def read(case, name, certificate):
    """The answer, and why it is refused."""
    document = base64.b64encode((DOCUMENTS / name).read_bytes()).decode()
    response = OneLogin_Saml2_Response(settings(case, certificate), document)
    good = response.is_valid(REQUEST, case.get("answers"))
    return response, None if good else str(response.get_error())


taken = refused = 0
for case in about["cases"]:
    file = case["file"]
    response, why = read(case, f"{file}.xml", own)
    if case["name"] is None:
        assert "status code" in why, f"{file}: {why}"
        continue
    assert why is None, f"{file} was refused: {why}\n{case}"
    assert response.get_nameid() == case["name"], f"{file}: {response.get_nameid()!r}\n{case}"
    assert response.get_attributes() == case["said"], f"{file}: {response.get_attributes()}\n{case}"
    taken += 1
    for name, certificate in ((f"{file}.altered.xml", own), (f"{file}.xml", another)):
        _, why = read(case, name, certificate)
        assert why is not None and "ignature" in why, f"{name} was not refused for its signature: {why}"
        refused += 1
assert taken > 300 and refused == taken * 2

read_of_us = OneLogin_Saml2_IdPMetadataParser.parse((DOCUMENTS / "metadata.xml").read_text())["idp"]
assert read_of_us["entityId"] == about["issuer"]
assert read_of_us["singleSignOnService"]["url"] == about["sign_in"]
assert read_of_us["x509certMulti"]["signing"] == [body(own), body(another)]
print(f"python3-saml {version('python3-saml')}: took {taken} answers, read them back, and refused {refused}")
