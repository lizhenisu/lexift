#Requires -Version 7.4
# One disposable loopback listener for the Rust TLS rejection test. The
# key/certificate exist only in memory. No trust-store changes or private input.
using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates
using namespace System.Net
using namespace System.Net.Security
using namespace System.Net.Sockets

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$listener = [TcpListener]::new([IPAddress]::Loopback,0)
$key = [RSA]::Create(2048)
$timer = [Threading.CancellationTokenSource]::new([TimeSpan]::FromSeconds(10))
$certificate = $null
$client = $null
$stream = $null
try {
    $request = [CertificateRequest]::new('CN=Lexift local test',$key,[HashAlgorithmName]::SHA256,[RSASignaturePadding]::Pkcs1)
    $names = [SubjectAlternativeNameBuilder]::new()
    $names.AddIpAddress([IPAddress]::Loopback)
    $request.CertificateExtensions.Add($names.Build())
    $now = [DateTimeOffset]::UtcNow
    $certificate = $request.CreateSelfSigned($now.AddMinutes(-2),$now.AddMinutes(5))
    $settings = [SslServerAuthenticationOptions]::new()
    $settings.ServerCertificateContext = [SslStreamCertificateContext]::Create($certificate,$null,$true)
    $settings.EnabledSslProtocols = [Security.Authentication.SslProtocols]::Tls12
    $listener.Start(1)
    [Console]::WriteLine($listener.LocalEndpoint.Port)
    $client = $listener.AcceptTcpClientAsync($timer.Token).AsTask().GetAwaiter().GetResult()
    $stream = [SslStream]::new($client.GetStream(),$false)
    try {
        [void]$stream.AuthenticateAsServerAsync($settings,$timer.Token).GetAwaiter().GetResult()
        $stream.ReadTimeout = 2500
        if ($stream.ReadByte() -ne -1) { throw 'unexpected HTTP bytes' }
    } catch [Security.Authentication.AuthenticationException],[IO.IOException] {
        # The client must terminate the TLS exchange without a request.
    }
    if ($timer.IsCancellationRequested) { throw 'fixture timed out' }
    [Console]::WriteLine('closed')
} finally {
    if ($null -ne $stream) { $stream.Dispose() }
    if ($null -ne $client) { $client.Dispose() }
    $listener.Stop()
    if ($null -ne $certificate) { $certificate.Dispose() }
    $timer.Dispose()
    $key.Dispose()
}
