-- An address that has a letter of another alphabet can look like somebody else's. So it is kept in plain
-- letters alone, a domain of another alphabet as `xn--`. The program writes it so before it gets here.
ALTER DOMAIN address ADD CONSTRAINT address_is_plain CHECK (octet_length(VALUE) = length(VALUE));
