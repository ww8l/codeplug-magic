# Load our FT-70D clone images through Yaesu's own ADMS-10, headless, by
# reflection: its header check (SerialProtocol.IsChk10Byte), Database.Decode(),
# everything it decoded, then Encode() and the bytes it would change. One line
# of JSON per image, for adms10_check.py.
# Set $exe (ADMS10.exe) and $dir (a folder of *.bin clone images) first.
$ErrorActionPreference = 'Stop'
[Environment]::CurrentDirectory = [IO.Path]::GetDirectoryName($exe)
$asm = [Reflection.Assembly]::LoadFrom($exe)
$bf = [Reflection.BindingFlags]'Static,NonPublic,Public,Instance'
$dbT = $asm.GetType('ADMS10.Database', $true)
$setT = $asm.GetType('ADMS10.Settings', $true)
$serT = $asm.GetType('ADMS10.SerialProtocol', $true)
$s = $setT.GetProperty('Instance', $bf).GetValue($null, $null)
$s.Language = 1
$s.Recv_flg = $true   # as after a receive: P1 / P2 then depend on the region
$datF = $dbT.GetField('dat', $bf)
$memT = $asm.GetType('ADMS10.BandMemory', $true)
$memProps = @($memT.GetProperties() | Where-Object { $_.Name -ne 'Bank' })
$setProps = @($dbT.GetProperties() | Where-Object { $_.GetIndexParameters().Length -eq 0 -and ($_.PropertyType -eq [int] -or $_.PropertyType -eq [string]) })
$ic = [Globalization.CultureInfo]::InvariantCulture
$lines = New-Object Collections.Generic.List[string]

foreach ($f in (Get-ChildItem $dir -Filter *.bin | Sort-Object Name)) {
    $file = [IO.File]::ReadAllBytes($f.FullName)
    $o = New-Object 'Collections.Generic.Dictionary[string,object]'
    $o['file'] = $f.Name
    $s.CpuType = [int]$file[5]; $s.CountryType = [int]$file[7]
    $hdr = New-Object byte[] 10; [Array]::Copy($file, 0, $hdr, 0, 10)
    $sp = [Runtime.Serialization.FormatterServices]::GetUninitializedObject($serT)
    $a = New-Object 'object[]' 1; $a[0] = [byte[]]$hdr
    try { $o['header'] = [bool]$serT.GetMethod('IsChk10Byte', $bf).Invoke($sp, $a) } catch { $o['header'] = 'REFUSED ' + $_.Exception.Message }
    $db = [Activator]::CreateInstance($dbT)
    # Not through an `if` expression or a pipeline: those hand back a copy.
    [byte[]]$dat = $datF.GetValue($db)
    [Array]::Copy($file, 10, $dat, 0, 65216)
    $orig = [byte[]]$dat.Clone()
    try { $db.Decode(); $o['decode'] = 'ok' } catch { $o['decode'] = "$($_.Exception.InnerException)" }
    $set = New-Object 'Collections.Generic.Dictionary[string,object]'
    foreach ($p in $setProps) { $set[$p.Name] = $p.GetValue($db, $null) }
    for ($i = 0; $i -lt 10; $i++) { $set["Dtmf$i"] = [string]$db.DtmfMemory[$i].Code }
    $o['settings'] = $set
    if ($f.Name -eq 'ours.bin' -or $f.Name -like 'wide_*') {
        $mems = New-Object Collections.ArrayList
        for ($i = 0; $i -lt 900; $i++) {
            $m = $db.NormalMemory[$i]
            if (-not ($file[0x280A + $i] -band 1)) { continue }
            $d = New-Object 'Collections.Generic.Dictionary[string,object]'
            $d['number'] = $i + 1
            foreach ($p in $memProps) {
                $v = $p.GetValue($m, $null)
                $d[$p.Name] = if ($v -is [decimal]) { $v.ToString($ic) } else { $v }
            }
            $b = @(); for ($k = 0; $k -lt 24; $k++) { if ($m.Bank[$k]) { $b += ($k + 1) } }
            $d['Banks'] = $b -join ','
            [void]$mems.Add($d)
        }
        $o['memories'] = $mems
        $o['banks'] = @(0..23 | ForEach-Object { $k = $db.MemoryBank[$_]; ($k.GetType().GetProperties() | Where-Object { $_.PropertyType -eq [string] } | ForEach-Object { [string]$_.GetValue($k, $null) }) -join '|' })
    }
    # The same bytes from an export radio, whose P1 / P2 lists lack WX ALERT.
    $s.CpuType = 2; $s.CountryType = 3
    $dx = [Activator]::CreateInstance($dbT)
    [byte[]]$dd = $datF.GetValue($dx); [Array]::Copy($file, 10, $dd, 0, 65216)
    $dx.Decode(); $o['export_p'] = @([int]$dx.Config_P1, [int]$dx.Config_P2)
    $dx.Encode(); $o['export_p_bytes'] = @([int]$dd[0x4FB - 10], [int]$dd[0x4FC - 10])
    $s.CpuType = [int]$file[5]; $s.CountryType = [int]$file[7]
    try { $db.Encode(); $o['encode'] = 'ok' } catch { $o['encode'] = "$($_.Exception.InnerException)" }
    $diff = New-Object Collections.ArrayList
    for ($i = 0; $i -lt 65216; $i++) { if ($orig[$i] -ne $dat[$i]) { [void]$diff.Add(('{0:X4}:{1:X2}>{2:X2}' -f ($i + 10), $orig[$i], $dat[$i])) } }
    $o['diffs'] = $diff.Count
    $o['diff'] = @($diff | Select-Object -First 6000)
    $lines.Add((ConvertTo-Json $o -Depth 6 -Compress))
}
$lines -join "`n"
