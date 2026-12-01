$ErrorActionPreference = 'Stop'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$taskName = "ConduitHost-$sid-$env:CONDUIT_TASK_ROOT_HASH"
$directory = $env:CONDUIT_TASK_ROOT
$binary = $env:CONDUIT_TASK_BINARY
$arguments = 'host service run --state-dir "' + $directory + '"'
$action = New-ScheduledTaskAction -Execute $binary -Argument $arguments -WorkingDirectory $directory
$principal = New-ScheduledTaskPrincipal -UserId $sid -LogonType Interactive -RunLevel Limited
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $sid
$settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries

$previous = Get-ScheduledTask -TaskName $taskName -TaskPath '\' -ErrorAction SilentlyContinue
if ($null -ne $previous) {
    if ($previous.Principal.UserId -ne $sid) {
        $previousSid = ([Security.Principal.NTAccount]::new($previous.Principal.UserId)).
            Translate([Security.Principal.SecurityIdentifier]).Value
        if ($previousSid -ne $sid) { throw 'Existing Conduit task belongs to a different Windows principal' }
    }
    Stop-ScheduledTask -InputObject $previous
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ((Get-ScheduledTask -TaskName $taskName -TaskPath '\').State -eq 'Running') {
        if ($timer.Elapsed.TotalSeconds -ge 10) { throw 'Previous Conduit task did not stop' }
        Start-Sleep -Milliseconds 100
    }
}
Register-ScheduledTask -TaskName $taskName -TaskPath '\' -Action $action -Principal $principal `
    -Trigger $trigger -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName $taskName -TaskPath '\'
