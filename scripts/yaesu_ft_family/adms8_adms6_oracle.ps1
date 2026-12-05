# Load our card files through Yaesu's own ADMS-8 (FT2D) / ADMS-6 (FT-1D),
# headless, by reflection: the programmer's own checksum test, its own
# ReadSdData split, ConvertEepromDataToDispData, then a dump of what it decoded;
# then ConvertDispDataToEepromData and a diff against the bytes it was given.
# Usage (in the VM worker): set $exe, $ns, $files before dot-sourcing.
$ErrorActionPreference = 'Stop'
[Environment]::CurrentDirectory = [IO.Path]::GetDirectoryName($exe)
$asm = [Reflection.Assembly]::LoadFrom($exe)
$T = { param($n) $asm.GetType("$ns.$n", $true) }
$mdbT = & $T 'MemoryDataBase'
$mojiT = & $T 'mojiConvert'
$moji = [Activator]::CreateInstance($mojiT)
$out = New-Object System.Text.StringBuilder

function hex($b) {
    if ($b -is [byte[]]) { return (($b | ForEach-Object { $_.ToString('X2') }) -join '') }
    (@($b) | ForEach-Object { "$_" }) -join ','
}

foreach ($f in $files) {
    $file = [IO.File]::ReadAllBytes($f)
    [void]$out.AppendLine("FILE $f $($file.Length)")
    # MainForm.calc_chkSum / getChkSum, transcribed (they are private to a Form).
    $sum = 0
    for ($i = 0; $i -lt 65216; $i++) { $sum += $file[$i] }
    for ($i = 65536; $i -lt 130816; $i++) { $sum += $file[$i] }
    $stored = ([int]$file[130816] -shl 24) + ([int]$file[130817] -shl 16) + ([int]$file[130818] -shl 8) + $file[130819]
    [void]$out.AppendLine("CHKSUM calc=$sum stored=$stored ok=$($sum -eq $stored)")

    # cpuType 0 (USA) is ADMS's own default (Settings.cs). It picks the band table
    # `add_StepFreq` rounds against, which throws for a frequency outside the
    # US receiver's coverage (the cellular blocks) — the source of the seeds' gaps.
    $m = [Activator]::CreateInstance($mdbT, [object[]]@([int]0))
    $ee = $m.eepromDataArray
    # MainForm.ReadSdData.
    for ($i = 0; $i -lt 65216; $i++) { $ee[$i] = $file[$i] }
    for ($j = 0; $j -lt 65280; $j++) { $ee[$j + 65216] = $file[$j + 65536] }
    $orig = [byte[]]$ee.Clone()
    $ok = $m.ConvertEepromDataToDispData()
    [void]$out.AppendLine("DECODE $ok")

    $md = $m.memData
    for ($i = 0; $i -lt 16; $i++) {
        $c = $md.memChNorm[$i]; $d = $md.memDir[$i]
        $name = $moji.cnvMemoryToDisplay($c.ANcode, $c.ANWidth, 16)
        [void]$out.AppendLine(("MEM {0} busy={1} white={2} rxnon={3} rx={4} shift={5} offs={6} mode={7} sql={8} tone={9} dcs={10} pwr={11} att={12} step={13} name=[{14}] code={15}" -f
            ($i + 1), $d.Busy, $d.White, $d.RadioRecvNon, $c.SRFreq, $c.RptrSeft, $c.SeftSendFreq, $c.SRMode, $c.SqlType,
            $c.ToneFreq, $c.DcsCode, $c.TxPower, $c.Att, $c.StepFreq, $name, (hex $c.ANcode)))
    }
    $live = 0; for ($i = 0; $i -lt 900; $i++) { if ($md.memDir[$i].Busy -ne 0) { $live++ } }
    [void]$out.AppendLine("LIVE $live")
    for ($b = 0; $b -lt 24; $b++) {
        $bk = $md.memBankCh[$b]
        $mem = @(); for ($k = 0; $k -lt 100; $k++) { if ($bk.Num[$k] -ne 2047 -or $bk.Type[$k] -ne 31) { $mem += "$($bk.Type[$k]):$($bk.Num[$k])" } }
        $code = New-Object byte[] 16; for ($k = 0; $k -lt 16; $k++) { $code[$k] = $md.bankNameCode[$b, $k] }
        $bn = $moji.cnvMemoryToDisplay($code, $md.bankNameWidth[$b], 16)
        if ($b -lt 3 -or $mem.Count) { [void]$out.AppendLine("BANK $($b + 1) name=[$bn] width=$($md.bankNameWidth[$b]) members=$($mem -join ',')") }
    }
    # Every public SetMode field, for the settings comparison.
    $sd = $m.setData
    foreach ($fl in $sd.GetType().GetFields()) {
        $v = $fl.GetValue($sd)
        if ($v -is [array]) { $v = hex $v }
        [void]$out.AppendLine("SET $($fl.Name)=$v")
    }

    # Re-encode what it decoded and diff against what it was given. A string
    # the decoder left null (a digipath slot it skipped) is "" to the form that
    # would normally sit in between; the encoder cannot take a null.
    $nulls = @()
    foreach ($fl in $sd.GetType().GetFields()) {
        if ($fl.FieldType -eq [string] -and $fl.GetValue($sd) -eq $null) { $fl.SetValue($sd, ''); $nulls += $fl.Name }
        if ($fl.FieldType -eq [string[]]) {
            $a = $fl.GetValue($sd)
            for ($k = 0; $k -lt $a.Length; $k++) { if ($a[$k] -eq $null) { $a[$k] = ''; $nulls += "$($fl.Name)[$k]" } }
        }
    }
    [void]$out.AppendLine("NULLS " + ($nulls -join ','))
    $ok2 = $m.ConvertDispDataToEepromData()
    $diff = @()
    for ($i = 0; $i -lt $orig.Length; $i++) { if ($orig[$i] -ne $ee[$i]) { $diff += $i } }
    [void]$out.AppendLine("REENCODE $ok2 differing=$($diff.Count)")
    foreach ($i in ($diff | Select-Object -First 40)) {
        [void]$out.AppendLine(("  body 0x{0:X5} ours {1:X2} adms {2:X2}" -f $i, $orig[$i], $ee[$i]))
    }
}
$out.ToString()
