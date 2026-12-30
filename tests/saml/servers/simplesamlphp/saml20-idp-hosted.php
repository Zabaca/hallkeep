<?php

// As its guide has it. What an admin then has to add is in the test, which writes it to the file.
$metadata['https://simplesamlphp.northwind.example/'] = [
    'host' => '__DEFAULT__',
    'privatekey' => 'server.key',
    'certificate' => 'server.crt',
    'auth' => 'northwind',
] + (json_decode(@file_get_contents('/given/more.json') ?: '[]', true));
