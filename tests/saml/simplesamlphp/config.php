<?php

// What it comes with, and what every installation has to say for itself.
require __DIR__ . '/config.php.dist';
$config = [
    'baseurlpath' => 'https://' . getenv('APP_HOST') . '/simplesaml/',
    'secretsalt' => 'only-for-this-test',
    'auth.adminpassword' => 'only-for-this-test',
    'admin.checkforupdates' => false,
    'logging.handler' => 'errorlog',
    // The file with what Hallkeep says of itself, which the test fetches from its address, as cron would.
    'metadata.sources' => [['type' => 'xml', 'file' => '/tmp/hallkeep.xml']],
] + $config;
