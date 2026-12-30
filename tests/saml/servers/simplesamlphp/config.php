<?php

// SimpleSAMLphp as a company's own login server. What every installation has to say for itself, and that it is one.
require __DIR__ . '/config.php.dist';
$config = [
    'baseurlpath' => 'https://simplesamlphp.northwind.example/simplesaml/',
    'secretsalt' => 'only-for-this-test',
    'auth.adminpassword' => 'only-for-this-test',
    'admin.checkforupdates' => false,
    'logging.handler' => 'errorlog',
    'enable.saml20-idp' => true,
    'module.enable' => ['exampleauth' => true, 'core' => true, 'admin' => true, 'saml' => true],
    'certdir' => '/given/',
    'metadatadir' => '/settings/',
    // What Hallkeep says of itself, as the test puts it there.
    'metadata.sources' => [['type' => 'flatfile'], ['type' => 'xml', 'file' => '/given/hallkeep.xml']],
] + $config;
