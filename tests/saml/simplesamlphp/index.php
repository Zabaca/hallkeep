<?php

// The app itself: nobody sees this page without having signed in, and it shows what it was told of them.
require '/srv/simplesamlphp/src/_autoload.php';
$sign_in = new \SimpleSAML\Auth\Simple('default-sp');
$sign_in->requireAuth(['ReturnTo' => 'https://' . getenv('APP_HOST') . $_SERVER['REQUEST_URI']]);
$name = $sign_in->getAuthData('saml:sp:NameID');
header('Content-Type: application/json');
echo json_encode([
    'name' => $name->getValue(),
    'format' => $name->getFormat(),
    'attributes' => $sign_in->getAttributes(),
]);
