#!/usr/bin/env python3
"""Makes the answers of a customer's SAML server that Hallkeep has to refuse, and some that it has to take.

    tests/saml/hostile/make.py          writes answers/*.xml, answers/cases.json and the certificates
    tests/saml/hostile/make.py --list   writes answers/cases.json alone, and leaves the answers as they are
    tests/saml/hostile/make.py --more   as --list, and writes the answers by the newest key, which it makes anew

Needs Python and openssl, and none of what is judged with it. It writes canonical XML itself, so that what
is signed is the text as it stands here. The keys are made anew each time and thrown away.

Robin is whom the customer's server signed. Olive is an owner, whom nobody signed: whoever reads her in one
of these has been deceived.

`refuses` is what is wrong with an answer. It was written before there was code to read one, and the code is held
against it: it is never changed to fit. `says` is what Hallkeep says first, and SAYS has those where that is
another word.
"""

import base64
import hashlib
import hmac
import json
import pathlib
import re
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
OUT = HERE / "answers"

SAMLP = "urn:oasis:names:tc:SAML:2.0:protocol"
SAML = "urn:oasis:names:tc:SAML:2.0:assertion"
DS = "http://www.w3.org/2000/09/xmldsig#"
EXC = "http://www.w3.org/2001/10/xml-exc-c14n#"
ENVELOPED = DS + "enveloped-signature"
SHA256 = "http://www.w3.org/2001/04/xmlenc#sha256"
SHA1 = DS + "sha1"
RSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"
RSA_SHA1 = DS + "rsa-sha1"
HMAC_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#hmac-sha256"

# What whoever judges these has to go by.
AT = "2027-01-10T12:01:00Z"
US = "https://login.example.com/outside/7/metadata"
BACK_TO = "https://login.example.com/outside/7/answer"
THEM = "https://sso.northwind.example/metadata"
ASKED = "_asked-1"
ROBIN = "robin@northwind.example"
OLIVE = "olive@northwind.example"
# A case that names no certificate goes by the one in `given`.
AFTER = "northwind-after.pem"

# Often two things are wrong at once, and one of them is found first. Each of these is true of the answer as well.
SAYS = {
    # The signature on the one read is good. What is wrong is that there is another one.
    "wrapped-3": "one-assertion",
    # Nobody signed the one that stands where it is read.
    "in-advice": "signature",
    "signature-under-xml-xmlns": "signature",
    # There is no one signature over what the answer says, or it is over two things.
    "two-signed": "signature",
    "two-references": "signature",
    # What is signed stands in something that is no SAML answer, and nobody signed that.
    "another-namespace": "signature",
    "another-root": "signature",
    # The way of signing that they name is not one that we take, so nothing is looked up or counted.
    "covers-another-site": "algorithm",
    "covers-a-file": "algorithm",
    "name-left-out": "algorithm",
    "a-program-in-it": "algorithm",
    # A namespace that is no whole address, which the reader does not take from anybody.
    "void-digest": "form",
    "void-signature": "form",
    # A form that is right, around a name that is none.
    "no-name": "name",
}


def b64(raw):
    return base64.b64encode(raw).decode()


def openssl(*arguments, given=b""):
    return subprocess.run(["openssl", *arguments], input=given, capture_output=True, check=True).stdout


class Key:
    def __init__(self, folder, name):
        self.key = str(folder / f"{name}.key")
        self.pem = str(folder / f"{name}.pem")
        openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "7300",
                "-subj", f"/CN={name}.example", "-keyout", self.key, "-out", self.pem)
        self.certificate = "".join(pathlib.Path(self.pem).read_text().split("\n")[1:-2])

    def sign(self, text, digest="-sha256"):
        return b64(openssl("dgst", digest, "-sign", self.key, given=text.encode()))


def reference(to, signed, digest=SHA256, transforms=(ENVELOPED, EXC), value=None):
    """`signed` is what stands signed, in its canonical form."""
    kind = hashlib.sha1 if digest == SHA1 else hashlib.sha256
    value = b64(kind(signed.encode()).digest()) if value is None else value
    inner = "".join(t if t.startswith("<") else f'<ds:Transform Algorithm="{t}"></ds:Transform>' for t in transforms)
    return (f'<ds:Reference URI="{to}"><ds:Transforms>{inner}</ds:Transforms>'
            f'<ds:DigestMethod Algorithm="{digest}"></ds:DigestMethod><ds:DigestValue>{value}</ds:DigestValue></ds:Reference>')


def signed_info(references, method=RSA_SHA256, c14n=EXC):
    return (f'<ds:SignedInfo xmlns:ds="{DS}"><ds:CanonicalizationMethod Algorithm="{c14n}"></ds:CanonicalizationMethod>'
            f'<ds:SignatureMethod Algorithm="{method}"></ds:SignatureMethod>{references}</ds:SignedInfo>')


def signature(info, value, certificate, more=""):
    # The namespace stands on Signature and would stand on SignedInfo if that were written alone.
    inside = info.replace(f'<ds:SignedInfo xmlns:ds="{DS}">', "<ds:SignedInfo>")
    key = f"<ds:KeyInfo><ds:X509Data><ds:X509Certificate>{certificate}</ds:X509Certificate></ds:X509Data></ds:KeyInfo>" if certificate else ""
    return f'<ds:Signature xmlns:ds="{DS}">{inside}<ds:SignatureValue>{value}</ds:SignatureValue>{key}{more}</ds:Signature>'


HOLE = "{{signature}}"


def signs(key, text, to, method=RSA_SHA256, digest=SHA256, **more):
    """Puts a signature of the whole of `text` into its hole."""
    info = signed_info(reference(to, text.replace(HOLE, ""), digest), method)
    value = key.sign(info, "-sha1" if method == RSA_SHA1 else "-sha256")
    return text.replace(HOLE, signature(info, value, more.get("certificate", key.certificate)), 1)


def assertion(name=ROBIN, ID="_assertion-1", issuer=THEM, audience=US, recipient=BACK_TO, asked=ASKED,
              until="2027-01-10T12:05:00Z", since="2027-01-10T11:59:00Z", method="urn:oasis:names:tc:SAML:2.0:cm:bearer",
              name_id=None, conditions=None, confirmation=None, advice="", more="", version="2.0", attributes=None):
    name_id = name_id or f'<saml:NameID Format="urn:oasis:names:tc:SAML:2.0:nameid-format:persistent">{name}</saml:NameID>'
    answers = f' InResponseTo="{asked}"' if asked else ""
    if confirmation is None:
        confirmation = (f'<saml:SubjectConfirmation Method="{method}"><saml:SubjectConfirmationData{answers} NotOnOrAfter="{until}"'
                        f' Recipient="{recipient}"></saml:SubjectConfirmationData></saml:SubjectConfirmation>')
    if conditions is None:
        conditions = (f'<saml:Conditions NotBefore="{since}" NotOnOrAfter="{until}"><saml:AudienceRestriction>'
                      f"<saml:Audience>{audience}</saml:Audience></saml:AudienceRestriction></saml:Conditions>")
    if attributes is None:
        attributes = (f'<saml:AttributeStatement><saml:Attribute Name="email"><saml:AttributeValue>{name}</saml:AttributeValue>'
                      "</saml:Attribute></saml:AttributeStatement>")
    return (f'<saml:Assertion xmlns:saml="{SAML}" ID="{ID}" IssueInstant="2027-01-10T12:00:00Z" Version="{version}">'
            f"<saml:Issuer>{issuer}</saml:Issuer>{HOLE}<saml:Subject>{name_id}{confirmation}</saml:Subject>{conditions}{advice}"
            f'<saml:AuthnStatement AuthnInstant="2027-01-10T12:00:00Z" SessionIndex="_session-1"><saml:AuthnContext>'
            "<saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef>"
            f"</saml:AuthnContext></saml:AuthnStatement>{attributes}{more}</saml:Assertion>")


def response(inside, ID="_response-1", destination=BACK_TO, asked=ASKED, issuer=THEM,
             status="urn:oasis:names:tc:SAML:2.0:status:Success", before="", root="Response", declares="", attributes=""):
    answers = f' InResponseTo="{asked}"' if asked else ""
    return (f'<samlp:{root} xmlns:samlp="{SAMLP}"{declares} Destination="{destination}" ID="{ID}"{answers}'
            f' IssueInstant="2027-01-10T12:00:00Z" Version="2.0"{attributes}><saml:Issuer xmlns:saml="{SAML}">{issuer}</saml:Issuer>{HOLE}{before}'
            f'<samlp:Status><samlp:StatusCode Value="{status}"></samlp:StatusCode></samlp:Status>{inside}</samlp:{root}>')


def cases(theirs, before, stranger, after):
    """Each is a name, what it is, how it has to end, and the text."""
    all_cases = []

    def takes(name, what, text, reads=ROBIN):
        all_cases.append((name, what, {"takes": reads}, text))

    def refuses(name, why, what, text):
        all_cases.append((name, what, {"refuses": why}, text))

    def whole_or_no(name, what, text, reads):
        """May be refused, or read as nothing but this."""
        all_cases.append((name, what, {"refuses": "form", "or_reads": reads}, text))

    def bare(text):
        return text.replace(HOLE, "")

    def one(text, **given):
        """An answer that is not signed, with this in it."""
        return bare(response(text, **given))

    ok = signs(theirs, assertion(), "#_assertion-1")
    its_signature = re.search(r"<ds:Signature .*?</ds:Signature>", ok, re.S)[0]
    unsigned = bare(assertion())
    evil = bare(assertion(OLIVE, ID="_evil"))
    whole = signs(theirs, response(unsigned), "#_response-1")
    whole_signature = re.search(r"<ds:Signature .*?</ds:Signature>", whole, re.S)[0]

    # --- To be taken -------------------------------------------------------------------------------
    takes("good-assertion", "The assertion is signed", one(ok))
    takes("good-response", "The answer is signed, the assertion in it is not by itself", whole)
    takes("good-both", "Both are signed", signs(theirs, response(ok), "#_response-1"))
    takes("good-no-key-info", "No certificate comes along",
          one(signs(theirs, assertion(), "#_assertion-1", certificate="")))
    odd = "zo\u00eb.\u5c71\u7530&amp;co@northwind.example"
    takes("good-letters", "Letters of other alphabets and an ampersand", one(signs(theirs, assertion(odd), "#_assertion-1")),
          odd.replace("&amp;", "&"))
    takes("good-written-otherwise", "The same XML written in another way: an order of attributes, short tags, quotes, references",
          one(ok).replace(f'Destination="{BACK_TO}" ID="_response-1"', f"ID='_response-1'\n  Destination = '{BACK_TO}'")
          .replace("></saml:SubjectConfirmationData>", "/>").replace("></ds:Transform>", " />")
          .replace(f"{ROBIN}</saml:NameID>", "&#x72;obin@northwind.example</saml:NameID>"))
    lines = "\n".join(re.findall(".{1,76}", re.search("<ds:SignatureValue>(.*?)<", ok)[1]))
    takes("good-lines", "The signature stands in lines, as many servers write it",
          one(re.sub("<ds:SignatureValue>.*?<", lambda _: f"<ds:SignatureValue>\n{lines}\n<", ok)))

    # OpenSAML, and so Shibboleth and others, names prefixes in the signature (InclusiveNamespaces). The namespaces
    # of those are signed wherever they are declared, also outside of the assertion and where only a value uses them.
    # A list that is signed with the default namespace says "#default".
    xs = ' xmlns:xs="http://www.w3.org/2001/XMLSchema"'
    text_of = lambda declares: (f'<saml:AttributeStatement><saml:Attribute Name="email"><saml:AttributeValue{declares} xmlns:xsi='
                                f'"http://www.w3.org/2001/XMLSchema-instance" xsi:type="xs:string">{ROBIN}</saml:AttributeValue>'
                                "</saml:Attribute></saml:AttributeStatement>")

    def listed(what_stands, what_is_signed, in_reference="", in_list="", around="", list_declares=""):
        """The prefixes that the reference names and those that the list of what is signed names."""
        names = lambda prefixes: f'<ec:InclusiveNamespaces xmlns:ec="{EXC}" PrefixList="{prefixes}"></ec:InclusiveNamespaces>' if prefixes else ""
        step = f'<ds:Transform Algorithm="{EXC}">{names(in_reference)}</ds:Transform>'
        info = signed_info(reference("#_assertion-1", what_is_signed, transforms=(ENVELOPED, step)))
        info = info.replace("</ds:CanonicalizationMethod>", names(in_list) + "</ds:CanonicalizationMethod>")
        value = after.sign(info.replace(f'<ds:SignedInfo xmlns:ds="{DS}">', f'<ds:SignedInfo xmlns:ds="{DS}"{list_declares}>'))
        return one(what_stands.replace(HOLE, signature(info, value, after.certificate)), declares=around)

    def takes_newest(name, what, text):
        takes(name, what, text)
        all_cases[-1][2]["certificate"] = AFTER

    typed = assertion(attributes=text_of(""))
    saml_ns = f' xmlns:saml="{SAML}"'
    with_xs = bare(typed).replace(saml_ns, saml_ns + xs, 1)
    takes_newest("good-prefix-list", "The signature names a prefix that is declared outside of the assertion",
                 listed(typed, with_xs, in_reference="xs", around=xs))
    takes_newest("good-prefix-list-of-the-list", "The same for the list of what is signed",
                 listed(typed, bare(typed), in_list="xs", around=xs, list_declares=xs))
    takes_newest("good-prefix-list-twice", "Both of them name it", listed(typed, with_xs, "xs", "xs", xs, xs))
    inside = assertion(attributes=text_of(xs))
    takes_newest("good-prefix-list-inside", "The prefix is declared where it is used, in the assertion",
                 listed(inside, bare(inside), in_reference="xs"))
    nobodys = ' xmlns="https://northwind.example/"'
    takes_newest("good-prefix-list-default", "The signature names the default namespace too, which is declared outside",
                 listed(typed, with_xs.replace(saml_ns, nobodys + saml_ns, 1), in_reference="xs #default", around=nobodys + xs))

    # --- The eight ways of wrapping (Somorovsky and others, 2012, as SAML Raider numbers them) ----
    empty_whole = whole.replace(whole_signature, "")
    evil_whole = response(evil, ID="_evil-response")
    refuses("wrapped-1", "signature", "The signed answer inside the signature of a forged one",
            evil_whole.replace(HOLE, whole_signature.replace("</ds:Signature>", empty_whole + "</ds:Signature>")))
    refuses("wrapped-2", "signature", "The signed answer beside its signature, in a forged one",
            evil_whole.replace(HOLE, empty_whole + whole_signature))
    refuses("wrapped-3", "signature", "A forged assertion before the signed one", one(evil + ok))
    refuses("wrapped-4", "signature", "The signed assertion inside a forged one",
            one(evil.replace("</saml:Assertion>", ok + "</saml:Assertion>")))
    evil_signed = assertion(OLIVE, ID="_evil").replace(HOLE, its_signature)
    refuses("wrapped-5", "signature", "A forged assertion with the signature, the signed one behind it", one(evil_signed + unsigned))
    refuses("wrapped-6", "signature", "The signed assertion inside the signature of a forged one",
            one(evil_signed.replace("</ds:Signature>", unsigned + "</ds:Signature>")))
    # The standard lets anything stand in Extensions. An answer with a second assertion there is turned away all the same.
    refuses("wrapped-7", "one-assertion", "A forged assertion in Extensions, before the signed one",
            one(ok, before=f"<samlp:Extensions>{evil}</samlp:Extensions>"))
    refuses("wrapped-8", "signature", "The signed assertion in an Object of the signature of a forged one",
            one(evil_signed.replace("</ds:Signature>", f"<ds:Object>{unsigned}</ds:Object></ds:Signature>")))

    # --- And what came after them -----------------------------------------------------------------
    same = bare(assertion(OLIVE))
    refuses("same-id-before", "signature", "As 3, and the forged one has the same ID", one(same + ok))
    refuses("same-id-behind", "signature", "The forged one with the same ID stands behind", one(ok + same))
    refuses("same-id-around", "signature", "As 4, with the same ID", one(same.replace("</saml:Assertion>", ok + "</saml:Assertion>")))
    refuses("same-id-signature-moved", "signature", "As 5, with the same ID",
            one(assertion(OLIVE).replace(HOLE, its_signature) + unsigned))
    refuses("unsigned-behind", "one-assertion", "One that nobody signed behind the signed one", one(ok + evil))
    refuses("in-advice", "form", "The signed one, in the advice of a forged one",
            one(bare(assertion(OLIVE, ID="_evil", advice=f"<saml:Advice>{ok}</saml:Advice>"))))
    refuses("signature-in-extensions", "signature", "The signature stands in Extensions with the signed one, the forged one where it belongs",
            one(evil, before=f"<samlp:Extensions>{ok}</samlp:Extensions>"))
    refuses("signature-in-status", "signature", "The signed one is hidden in the details of the status",
            one(evil).replace("</samlp:Status>", f"<samlp:StatusDetail>{ok}</samlp:StatusDetail></samlp:Status>"))
    refuses("two-signed", "one-assertion", "Two assertions, both signed",
            one(ok + signs(theirs, assertion("kim@northwind.example", ID="_assertion-2"), "#_assertion-2")))
    refuses("two-in-signed-response", "one-assertion", "Two assertions in an answer that is signed",
            signs(theirs, response(unsigned + bare(assertion("kim@northwind.example", ID="_assertion-2"))), "#_response-1"))
    refuses("another-id-attribute", "signature", "The answer has the ID of the signed one in another namespace",
            one(evil, before=f"<samlp:Extensions>{ok}</samlp:Extensions>", ID="_evil-response", attributes=' samlp:ID="_assertion-1"')
            .replace(HOLE, ""))
    polluted = assertion(OLIVE, ID="_evil").replace('ID="_evil"', 'ID="_evil" saml:ID="_assertion-1"').replace(HOLE, its_signature)
    refuses("id-twice-by-namespace", "signature", "The forged one has two IDs, one of them that of the signed one", one(polluted + unsigned))
    for name, spelled in (("id-in-two-letters", "Id"), ("id-in-small-letters", "id"), ("id-of-xml", "xml:id")):
        refuses(name, "signature", f"The forged one has the ID of the signed one as {spelled}",
                one(polluted.replace("saml:ID=", f"{spelled}=") + unsigned))
    refuses("signature-under-xml-xmlns", "form", "A signature whose namespace is declared where none can be (The Fragile Lock, 2025)",
            one(evil_signed.replace(f'<ds:Signature xmlns:ds="{DS}">', "<Signature xml:xmlns='http://www.w3.org/2000/09/xmldsig#'>")
                .replace("</ds:Signature>", "</Signature>").replace("<ds:", "<").replace("</ds:", "</") + unsigned))

    # --- Signatures that say too little ------------------------------------------------------------
    refuses("unsigned", "signature", "Nothing is signed", one(evil))
    refuses("signature-empty", "signature", "The signature has no value",
            one(re.sub("<ds:SignatureValue>.*?<", "<ds:SignatureValue><", ok)))
    refuses("altered-name", "signature", "Another name after signing", one(ok.replace(ROBIN, OLIVE)))
    refuses("altered-around", "signature", "The answer is signed, and its assertion was changed", whole.replace(ROBIN, OLIVE))
    refuses("altered-prefix", "signature", "A prefix that the signature names stands for something else, outside of the assertion",
            listed(typed, with_xs, in_reference="xs", around=xs.replace("XMLSchema", "Other")))
    all_cases[-1][2]["certificate"] = AFTER
    digest_of_evil = b64(hashlib.sha256(same.encode()).digest())
    refuses("altered-digest", "signature", "Another name, with the right digest for it",
            one(re.sub("<ds:DigestValue>.*?<", f"<ds:DigestValue>{digest_of_evil}<", ok).replace(ROBIN, OLIVE)))
    refuses("digest-in-a-comment", "signature", "The right digest for another name, in a comment (CVE-2025-29775)",
            one(ok.replace("<ds:DigestValue>", f"<ds:DigestValue><!--{digest_of_evil}-->").replace(ROBIN, OLIVE)))
    info = re.search("<ds:SignedInfo>.*?</ds:SignedInfo>", ok, re.S)[0]
    forged_info = re.sub("<ds:DigestValue>.*?<", f"<ds:DigestValue>{digest_of_evil}<", info)
    refuses("two-signed-infos", "signature", "Two lists of what is signed, the forged one first (CVE-2025-29774)",
            one(ok.replace(info, forged_info + info).replace(ROBIN, OLIVE)))
    refuses("two-signed-infos-behind", "signature", "The same, the forged one behind", one(ok.replace(info, info + forged_info).replace(ROBIN, OLIVE)))

    def with_info(text, info_text, key=theirs, value=None, certificate=None, more=""):
        value = key.sign(info_text) if value is None else value
        return text.replace(HOLE, signature(info_text, value, key.certificate if certificate is None else certificate, more))

    nothing = b64(hashlib.sha256(b"").digest())
    void = one(with_info(assertion(OLIVE), signed_info(reference("#_assertion-1", "", value=nothing))),
               declares=' xmlns:ns="1"').replace(' ID="_assertion-1"', ' ID="_assertion-1" ns:of="1"')
    refuses("void-digest", "signature", "A relative namespace, where some libraries take the digest of nothing, which was signed once", void)
    void_info = signed_info(reference("#_assertion-1", same)).replace("<ds:Reference ", '<ds:Reference xmlns:ns="1" ')
    refuses("void-signature", "signature", "The same for the list of what is signed, with a signature over nothing",
            one(with_info(assertion(OLIVE), void_info, value=theirs.sign(""))))
    refuses("covers-nothing", "signature", "Signed, and the list of what is signed is empty", one(with_info(assertion(OLIVE), signed_info(""))))
    refuses("covers-something-else", "signature", "Signed is something with another ID that is not there",
            one(with_info(assertion(OLIVE), signed_info(reference("#_gone", same)))))
    refuses("covers-another-site", "signature", "What is signed stands at another site",
            one(with_info(assertion(OLIVE), signed_info(reference("https://evil.example/signed.xml", same, transforms=(EXC,))))))
    refuses("covers-a-file", "signature", "What is signed is a file of ours",
            one(with_info(assertion(OLIVE), signed_info(reference("file:///etc/hostname", same, transforms=(EXC,))))))
    refuses("two-references", "form", "Two things are signed by one signature",
            one(with_info(assertion(), signed_info(reference("#_assertion-1", unsigned) + reference("#_response-1", one(unsigned))))))
    xpath = ('<ds:Transform Algorithm="http://www.w3.org/TR/1999/REC-xpath-19991116"><ds:XPath>not(ancestor-or-self::*'
             "[local-name()='NameID'])</ds:XPath></ds:Transform>")
    without_name = re.sub("<saml:NameID.*?</saml:NameID>", "", unsigned)
    refuses("name-left-out", "form", "A rule in the signature leaves the name out of what is signed",
            one(with_info(assertion(attributes=""), signed_info(reference("#_assertion-1", re.sub("<saml:AttributeStatement>.*?</saml:AttributeStatement>", "", without_name),
                                                         transforms=(ENVELOPED, xpath, EXC)))).replace(ROBIN, OLIVE)))
    xslt = ('<ds:Transform Algorithm="http://www.w3.org/TR/1999/REC-xslt-19991116"><xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">'
            '<xsl:template match="/">x</xsl:template></xsl:stylesheet></ds:Transform>')
    refuses("a-program-in-it", "form", "A stylesheet in the signature says what is signed",
            one(with_info(assertion(OLIVE), signed_info(reference("#_assertion-1", "x", transforms=(ENVELOPED, xslt))))))
    # A reference by ID leaves comments out, also where the form of XML would keep them (XML Signature, 4.4.3.3).
    commented = assertion(name_id=f"<saml:NameID>{OLIVE}<!-- -->.evil.example</saml:NameID>")
    whole_or_no("comments-signed", "The comment in the name was signed with it",
                one(with_info(commented, signed_info(reference("#_assertion-1", bare(commented).replace("<!-- -->", ""), transforms=(ENVELOPED, EXC + "WithComments"))))),
                f"{OLIVE}.evil.example")

    # --- Weak or wrong keys ------------------------------------------------------------------------
    refuses("sha1", "algorithm", "Signed with SHA-1", one(signs(theirs, assertion(), "#_assertion-1", method=RSA_SHA1, digest=SHA1)))
    refuses("sha1-digest", "algorithm", "Signed with SHA-256, over a digest with SHA-1", one(signs(theirs, assertion(), "#_assertion-1", digest=SHA1)))
    public = openssl("x509", "-in", theirs.pem, "-noout", "-pubkey")
    for name, secret in (("certificate", pathlib.Path(theirs.pem).read_bytes()), ("public-key", public), ("nothing", b"")):
        mac_info = signed_info(reference("#_assertion-1", same), HMAC_SHA256)
        refuses(f"hmac-with-{name}", "algorithm", f"A signature with a shared secret, which is the {name.replace('-', ' ')}",
                one(with_info(assertion(OLIVE), mac_info, value=b64(hmac.new(secret, mac_info.encode(), hashlib.sha256).digest()))))
    refuses("another-certificate", "certificate", "Signed by another customer, whose certificate comes along",
            one(signs(stranger, assertion(OLIVE), "#_assertion-1")))
    refuses("another-certificate-hidden", "certificate", "Signed by another customer, with the right certificate beside it",
            one(signs(stranger, assertion(OLIVE), "#_assertion-1", certificate=theirs.certificate)))
    refuses("another-certificate-both", "certificate", "Both certificates come along",
            one(signs(stranger, assertion(OLIVE), "#_assertion-1", certificate=f"{theirs.certificate}</ds:X509Certificate><ds:X509Certificate>{stranger.certificate}")))
    refuses("old-certificate", "certificate", "Signed with the key that they had before", one(signs(before, assertion(OLIVE), "#_assertion-1")))
    modulus = b64(bytes.fromhex(openssl("x509", "-in", stranger.pem, "-noout", "-modulus").decode().strip().split("=")[1]))
    refuses("bare-key", "certificate", "A bare key comes along in place of a certificate",
            one(signs(stranger, assertion(OLIVE), "#_assertion-1", certificate="")
                .replace("</ds:SignatureValue>", f"</ds:SignatureValue><ds:KeyInfo><ds:KeyValue><ds:RSAKeyValue><ds:Modulus>{modulus}</ds:Modulus>"
                         "<ds:Exponent>AQAB</ds:Exponent></ds:RSAKeyValue></ds:KeyValue></ds:KeyInfo>")))
    refuses("inside-is-another", "certificate", "The assertion is signed by a stranger, inside an answer that nobody signed",
            one(signs(stranger, assertion(OLIVE), "#_assertion-1"), before=""))

    # --- Names that can be read in two ways --------------------------------------------------------
    long_name = f"{OLIVE}.evil.example"
    long_one = signs(theirs, assertion(long_name), "#_assertion-1")
    whole_or_no("comment-in-name", "A comment put into the name, which no signature notices (2018)",
                one(long_one.replace(f"{long_name}</saml:NameID>", f"{OLIVE}<!-- -->.evil.example</saml:NameID>")), long_name)
    whole_or_no("comment-in-attribute", "The same in an attribute",
                one(long_one.replace(f"{long_name}</saml:AttributeValue>", f"{OLIVE}<!-- -->.evil.example</saml:AttributeValue>")), long_name)
    whole_or_no("cdata-in-name", "A part of the name stands in CDATA, which no signature notices",
                one(long_one.replace(f"{long_name}</saml:NameID>", f"{OLIVE}<![CDATA[.evil.example]]></saml:NameID>")), long_name)
    whole_or_no("comment-in-audience", "A comment in whom it is for", one(ok.replace(f"{US}</saml:Audience>", f"{US[:-3]}<!-- -->{US[-3:]}</saml:Audience>")), ROBIN)
    split = f"<saml:NameID>{OLIVE}<?x y?>.evil.example</saml:NameID>"
    whole_or_no("instruction-in-name", "An instruction to a program inside the name, signed with it",
                one(signs(theirs, assertion(name_id=split), "#_assertion-1")), long_name)
    nested = f"<saml:NameID>{OLIVE}<saml:x></saml:x>.evil.example</saml:NameID>"
    refuses("element-in-name", "form", "An element inside the name", one(signs(theirs, assertion(name_id=nested), "#_assertion-1")))
    two = f"<saml:NameID>{ROBIN}</saml:NameID><saml:NameID>{OLIVE}</saml:NameID>"
    refuses("two-names", "form", "Two names", one(signs(theirs, assertion(name_id=two), "#_assertion-1")))
    refuses("no-name", "form", "An empty name", one(signs(theirs, assertion(name=""), "#_assertion-1")))

    # --- XML that is more than it says -------------------------------------------------------------
    refuses("doctype", "form", "A DOCTYPE", '<!DOCTYPE x>' + one(ok))
    refuses("doctype-in-small-letters", "form", "A doctype, which is no XML", '<!doctype x>' + one(ok))
    refuses("doctype-entity", "form", "An entity that writes the name",
            f'<!DOCTYPE x [<!ENTITY who "{OLIVE}">]>' + one(evil.replace(OLIVE, "&who;")))
    refuses("doctype-file", "form", "An entity that is a file of ours",
            '<!DOCTYPE x [<!ENTITY who SYSTEM "file:///etc/hostname">]>' + one(evil.replace(OLIVE, "&who;")))
    refuses("doctype-attribute", "form", "An attribute that the DOCTYPE makes an ID",
            f'<!DOCTYPE x [<!ATTLIST saml:Assertion x ID #IMPLIED>]>' + one(evil_signed.replace('ID="_evil"', 'ID="_evil" x="_assertion-1"') + unsigned))
    laughs = "".join(f'<!ENTITY a{n} "{f"&a{n - 1};" * 10}">' for n in range(1, 10))
    refuses("doctype-laughs", "form", "Entities in entities, a thousand million times", f'<!DOCTYPE x [<!ENTITY a0 "ha">{laughs}]>' + one(evil.replace(OLIVE, "&a9;")))
    refuses("two-roots", "form", "A second answer behind the first", one(ok) + one(evil))
    refuses("attribute-twice", "form", "An attribute twice", one(ok).replace('ID="_response-1"', 'ID="_response-1" ID="_response-2"'))
    refuses("undeclared-prefix", "form", "A prefix that nobody declared", one(ok).replace("<samlp:Status>", "<nobody:x></nobody:x><samlp:Status>"))
    refuses("cut", "form", "The end is missing", one(ok)[:-20])
    refuses("another-namespace", "form", "Elements with the right names in a namespace that looks right",
            one(ok).replace(SAMLP, SAMLP + "/"))
    refuses("another-root", "form", "An answer about signing out", bare(response(ok, root="LogoutResponse")))
    refuses("assertion-alone", "form", "An assertion that is in no answer", ok)
    refuses("encoding-that-lies", "form", "It says that it is in an encoding in which it reads otherwise",
            '<?xml version="1.0" encoding="UTF-7"?>' + one(ok))
    encrypted = ('<saml:EncryptedAssertion xmlns:saml="' + SAML + '"><xenc:EncryptedData xmlns:xenc="http://www.w3.org/2001/04/xmlenc#">'
                 "<xenc:CipherData><xenc:CipherValue>AAAA</xenc:CipherValue></xenc:CipherData></xenc:EncryptedData></saml:EncryptedAssertion>")
    refuses("encrypted", "encrypted", "An encrypted assertion", one(encrypted))
    refuses("encrypted-beside", "encrypted", "An encrypted one beside the signed one", one(ok + encrypted))

    # --- Signed, and not for this moment, this place or this browser -------------------------------
    def signed(why, name, what, around=None, **given):
        refuses(name, why, what, one(signs(theirs, assertion(**given), "#_assertion-1"), **(around or {})))

    signed("audience", "for-another-app", "For another app of theirs", audience="https://other.example/metadata")
    signed("audience", "for-nobody-in-particular", "It does not say for whom",
           conditions='<saml:Conditions NotBefore="2027-01-10T11:59:00Z" NotOnOrAfter="2027-01-10T12:05:00Z"></saml:Conditions>')
    signed("audience", "for-us-and-only-another", "Two restrictions, and only one has us in it",
           conditions=f'<saml:Conditions NotOnOrAfter="2027-01-10T12:05:00Z"><saml:AudienceRestriction><saml:Audience>{US}</saml:Audience></saml:AudienceRestriction>'
           "<saml:AudienceRestriction><saml:Audience>https://other.example/metadata</saml:Audience></saml:AudienceRestriction></saml:Conditions>")
    signed("audience", "unknown-condition", "A condition that we do not know",
           conditions=f'<saml:Conditions NotOnOrAfter="2027-01-10T12:05:00Z"><saml:AudienceRestriction><saml:Audience>{US}</saml:Audience></saml:AudienceRestriction>'
           '<saml:Condition xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:type="OnlyOnMondays"></saml:Condition></saml:Conditions>')
    signed("address", "to-another-address", "It is for another address", recipient="https://other.example/answer")
    signed("address", "sent-to-another-address", "The answer around it is for another address", {"destination": "https://other.example/answer"})
    signed("issuer", "from-another-issuer", "Signed by them in the name of another", issuer="https://sso.other.example/metadata")
    signed("issuer", "issuer-of-the-answer", "The answer around it names another", {"issuer": "https://sso.other.example/metadata"})
    signed("request", "to-another-request", "It answers a request that this browser did not make", {"asked": "_asked-2"}, asked="_asked-2")
    signed("request", "to-another-request-inside", "The answer around it says ours, what is signed says another", asked="_asked-2")
    signed("request", "to-no-request", "Nobody asked", {"asked": None}, asked=None)
    signed("request", "to-no-request-inside", "Only the part that nobody signed says that it answers ours", asked=None)
    signed("time", "too-late", "It was over a while ago", until="2027-01-10T11:50:00Z", since="2027-01-10T11:45:00Z")
    signed("time", "too-early", "It begins in an hour", since="2027-01-10T13:00:00Z", until="2027-01-10T13:05:00Z")
    signed("time", "without-end", "It says of no end",
           confirmation=f'<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData InResponseTo="{ASKED}" Recipient="{BACK_TO}">'
           "</saml:SubjectConfirmationData></saml:SubjectConfirmation>")
    signed("form", "not-for-whoever-brings-it", "Whoever brings it has to show a key", method="urn:oasis:names:tc:SAML:2.0:cm:holder-of-key")
    signed("form", "without-confirmation", "It does not say how whoever brings it is known", confirmation="")
    signed("form", "old-version", "Version 1.1", version="1.1")
    signed("status", "they-said-no", "They said no, with an assertion all the same", {"status": "urn:oasis:names:tc:SAML:2.0:status:Responder"})
    refuses("they-said-no-alone", "status", "They said no", one("", status="urn:oasis:names:tc:SAML:2.0:status:Responder"))
    refuses("no-assertion", "one-assertion", "They said yes and nothing else, signed", signs(theirs, response(""), "#_response-1"))
    return all_cases


def main():
    # The keys are thrown away, so other answers would not be the ones that were judged.
    more = sys.argv[1:] == ["--more"]
    everything = not sys.argv[1:]
    assert everything or more or sys.argv[1:] == ["--list"], __doc__
    if everything:
        OUT.mkdir(exist_ok=True)
        for old in OUT.iterdir():
            old.unlink()
    with tempfile.TemporaryDirectory() as folder:
        keys = [Key(pathlib.Path(folder), name) for name in ("northwind", "northwind-before", "stranger", "northwind-after")]
        listed = []
        for name, what, ends, text in cases(*keys):
            assert HOLE not in text, name
            if everything or more and ends.get("certificate") == AFTER:
                (OUT / f"{name}.xml").write_text(text, encoding="utf-8", newline="")
            # One that is read as what was signed is not refused, and nothing is said of it.
            if "refuses" in ends and "or_reads" not in ends:
                ends["says"] = SAYS.get(name, ends["refuses"])
            listed.append({"name": name, "what": what, **ends})
        for key in keys:
            name = pathlib.Path(key.pem).name
            if everything or more and name == AFTER:
                (OUT / name).write_text(pathlib.Path(key.pem).read_text())
    names = [case["name"] for case in listed]
    # Also where capitals and small letters are one, as on a Mac.
    assert len({name.lower() for name in names}) == len(names)
    assert SAYS.keys() <= set(names)
    # Two are no files. The same answer twice, and a good one with a megabyte of spaces in it, are made by the test.
    given = {"at": AT, "us": US, "back_to": BACK_TO, "them": THEM, "asked": ASKED, "nobody_signed": OLIVE, "certificate": "northwind.pem"}
    (OUT / "cases.json").write_text(json.dumps({"given": given, "cases": listed}, indent=1, ensure_ascii=False) + "\n")
    print(f"{len(listed)} answers, {sum('takes' in case for case in listed)} of them to be taken")


if __name__ == "__main__":
    main()
