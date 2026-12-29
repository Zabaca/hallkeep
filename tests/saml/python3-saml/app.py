"""An app that python3-saml makes, as a small one in Python would. It signs what it asks, and shows who came.

It is set up with what Hallkeep says of itself, as somebody would paste it. `scripts/test-saml` starts it."""

import os
import subprocess
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit

from onelogin.saml2.auth import OneLogin_Saml2_Auth
from onelogin.saml2.idp_metadata_parser import OneLogin_Saml2_IdPMetadataParser
from onelogin.saml2.settings import OneLogin_Saml2_Settings

HOST = os.environ["APP_HOST"]
HERE = f"http://{HOST}"
KEY, CERTIFICATE = Path("/tmp/key.pem"), Path("/tmp/certificate.pem")
subprocess.run(
    ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=app"]
    + ["-keyout", KEY, "-out", CERTIFICATE],
    check=True,
    capture_output=True,
)
settings = {
    "strict": True,
    "sp": {
        "entityId": f"{HERE}/metadata",
        "assertionConsumerService": {"url": f"{HERE}/acs"},
        "NameIDFormat": "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress",
        "x509cert": CERTIFICATE.read_text(),
        "privateKey": KEY.read_text(),
    },
    "security": {
        "authnRequestsSigned": True,
        "wantMessagesSigned": True,
        "wantAssertionsSigned": True,
        "rejectDeprecatedAlgorithm": True,
    },
}
# The requests that nobody has answered yet.
asked = set()


class App(BaseHTTPRequestHandler):
    def auth(self, form=None):
        url = urlsplit(self.path)
        request = {
            "https": "off",
            "http_host": HOST,
            "script_name": url.path,
            "get_data": dict(parse_qsl(url.query)),
            "post_data": form or {},
        }
        return OneLogin_Saml2_Auth(request, settings)

    def say(self, status, text, **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(text.encode())

    def do_GET(self):
        if self.path == "/certificate":
            return self.say(200, CERTIFICATE.read_text())
        if self.path == "/metadata":
            own = OneLogin_Saml2_Settings(settings, sp_validation_only=True)
            return self.say(200, own.get_sp_metadata().decode())
        auth = self.auth()
        to = auth.login(return_to=f"{HERE}/first?page=1&more=<2>")
        asked.add(auth.get_last_request_id())
        self.say(302, "", Location=to)

    def do_POST(self):
        sent = self.rfile.read(int(self.headers["Content-Length"])).decode()
        if self.path == "/set-up":
            settings["idp"] = OneLogin_Saml2_IdPMetadataParser.parse(sent)["idp"]
            return self.say(200, "")
        form = dict(parse_qsl(sent, keep_blank_values=True))
        auth = self.auth(form)
        # It takes an answer to what it asked, and to each once.
        for one in list(asked):
            auth.process_response(request_id=one)
            if not auth.get_errors():
                asked.remove(one)
                name = (auth.get_attribute("displayName") or auth.get_attribute("name"))[0]
                return self.say(200, f"{name} is {auth.get_nameid()}, on {form['RelayState']}")
        self.say(403, f"{auth.get_errors()}: {auth.get_last_error_reason()}")

    def log_message(self, *_):
        pass


HTTPServer(("", 8000), App).serve_forever()
