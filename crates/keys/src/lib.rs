//! Hallkeep's secrets: the key ring that opens what the database holds encrypted, the keys that
//! sign tokens, and the random tokens and codes people and programs are handed. It depends on
//! `core` and on no other crate of ours. The cryptography is a library's (ADR 0004); this crate
//! decides only what is encrypted or signed, and with which key.
