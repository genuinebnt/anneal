# The Active Directory lab is GOAD, built by its own installer: https://orange-cyberdefense.github.io/GOAD/installation/windows/
# This puts in place what that page asks for, then starts it.

function New-DomainLab([string]$Lab) {
    $labs = @{ MINILAB = 'one server and one workstation'; 'GOAD-Light' = 'three servers, at least 20 GB of memory'; GOAD = 'five servers, at least 24 GB of memory' }
    $match = @($labs.Keys | Where-Object { $_ -eq $Lab })
    if (-not $match) { throw "Choose one of: $($labs.Keys -join ', ')" }
    $Lab = $match[0]
    $utility = 'https://releases.hashicorp.com/vagrant-vmware-utility/1.0.24/vagrant-vmware-utility_1.0.24_windows_amd64.msi'
    Write-Host "GOAD's $Lab ($($labs[$Lab])). Its installer needs these on this PC, and they are installed if missing:"
    Write-Host '  Git, Python 3.10, Vagrant, the Microsoft C++ runtime, and the Vagrant VMware utility with its plugins'
    Write-Host '  It then downloads Windows images and builds the domain, which takes hours and up to about 115 GB.'
    if (-not (Confirm-Lab 'Go on?')) { return }
    Get-VMwareTool 'vmrun.exe' | Out-Null
    foreach ($id in 'Git.Git', 'Python.Python.3.10', 'Hashicorp.Vagrant', 'Microsoft.VCRedist.2015+.x64') {
        if (-not (Test-PcTool ([pscustomobject]@{ winget = $id }))) {
            if ((Invoke-Winget @('install', '--id', $id, '--exact', '--source', 'winget', '--accept-package-agreements', '--accept-source-agreements')) -ne 0) { throw "$id did not install." }
        }
    }
    if (-not (Get-Service 'vagrant-vmware-utility' -ErrorAction SilentlyContinue)) {
        $msi = Get-LabFile $utility '8ee7bea062d7552a484b7d9ade369744e5cd9ab1b55eed8b7bd35a1b006666d6'
        $setup = Start-Process msiexec.exe -ArgumentList '/i', "`"$msi`"", '/passive' -Wait -PassThru
        if ($setup.ExitCode -notin 0, 3010) { throw "The Vagrant VMware utility did not install ($($setup.ExitCode))." }
    }
    # Programs installed a moment ago are not on this window's PATH yet.
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    & vagrant plugin install vagrant-reload vagrant-vmware-desktop winrm winrm-fs winrm-elevated
    if ($LASTEXITCODE -ne 0) { throw 'The Vagrant plugins did not install. Restart this PC once, then run this again.' }
    $folder = Join-Path (Get-LabPath 'domain') 'GOAD'
    if (-not (Test-Path $folder)) { & (Get-Git) clone --quiet --depth 1 https://github.com/Orange-Cyberdefense/GOAD $folder }
    Push-Location $folder
    try {
        & py -3.10 -m venv .env
        $python = Join-Path $folder '.env\Scripts\python.exe'
        & $python -m pip install --quiet -r noansible_requirements.yml
        if ($LASTEXITCODE -ne 0) { throw "GOAD's Python packages did not install." }
        & $python goad.py -t install -p vmware -l $Lab -m vm
        if ($LASTEXITCODE -ne 0) { throw 'GOAD stopped early. Run the same command again; it carries on.' }
    } finally { Pop-Location }
    Write-Good "$Lab is built, on 192.168.56.0/24. To let Kali in: .\lab join kali"
}

# Gives a machine a second network card on the domain's network.
function Join-Domain($Machine) {
    $card = @([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object {
            $_.Name -match 'VMnet\d+' -and @($_.GetIPProperties().UnicastAddresses | Where-Object { "$($_.Address)" -like '192.168.56.*' }).Count })
    if (-not $card) { throw 'No VMware network on 192.168.56.0/24 was found. Build the domain first: .\lab domain MINILAB' }
    $net = [regex]::Match($card[0].Name, 'VMnet\d+').Value
    if ($Machine.sealed) { throw "$($Machine.name) is sealed, and this would open it." }
    if (-not (Confirm-Lab "This adds a second network card on $net to $($Machine.name), after shutting it down. Go on?")) { return }
    Stop-Vm $Machine
    $settings = Read-Vmx $Machine.vmx
    $n = 0
    while ($settings["ethernet$n.present"] -eq 'TRUE') { $n++ }
    Set-Vmx $Machine.vmx @{ "ethernet$n.present" = 'TRUE'; "ethernet$n.virtualDev" = 'e1000'; "ethernet$n.connectionType" = 'custom'; "ethernet$n.vnet" = $net; "ethernet$n.addressType" = 'generated' }
    Write-Good "$($Machine.name) is on $net."
}
