<?php

$config = [
    'default-sp' => [
        'saml:SP',
        'entityID' => 'https://' . getenv('APP_HOST') . '/',
        'idp' => getenv('HALLKEEP_ISSUER'),
        // Where people go who come from their page of apps, without a request of this one.
        'RelayState' => 'https://' . getenv('APP_HOST') . '/',
        // Its guide says that it asks for a new name at each sign-in unless `NameIDPolicy` says otherwise. It does
        // not: what it sends says nothing of names (2.5.6).
    ],
];
