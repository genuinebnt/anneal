# The part of windows-check.cmd that ping can't do: firewalls drop pings but may still let connections through.
foreach ($address in @('1.1.1.1', '8.8.8.8') + $args) {
    foreach ($port in 53, 80, 443, 445) {
        $client = New-Object Net.Sockets.TcpClient
        $wait = $client.BeginConnect($address, $port, $null, $null).AsyncWaitHandle.WaitOne(1500)
        if ($wait -and $client.Connected) { Add-Content C:\lab\reach.txt "reached ${address}:$port" }
        $client.Close()
    }
}
Add-Content C:\lab\reach.txt '@@ports'
