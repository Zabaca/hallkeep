# Test vectors from outside

From [Wycheproof](https://github.com/C2SP/wycheproof) at commit `cb2308fa39a7451e03405ef4796d62dc9924d82d`, Apache-2.0. Nothing in a case was changed, only what is not used here was left out.

| File | From | What was kept |
|---|---|---|
| `aes_256_gcm.json` | `testvectors_v1/aes_gcm_test.json` | the group with 256 bit keys, 96 bit nonces and 128 bit tags |
| `jws.json` | `testvectors_v1/json_web_signature_test.json` | the groups whose key says RS256 or ES256, without the private keys |

`rfc7515.json` holds the examples of RFC 7515, appendices A.2 (RS256) and A.3 (ES256), with their line breaks removed. The private keys in it are the ones the RFC prints.
