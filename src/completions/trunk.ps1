# Completion for trunk in PowerShell:  trunk completions powershell | Out-String | Invoke-Expression
Register-ArgumentCompleter -Native -CommandName trunk -ScriptBlock {
    param($word, $line, $cursor)
    $words = @($line.CommandElements | Select-Object -Skip 1 | ForEach-Object { $_.ToString() })
    if ($word -eq '') { $words += '' }
    trunk complete '--' @words 2>$null | ForEach-Object {
        # Names come from other people, and most signs mean something to PowerShell. It also takes curly quotes for quotes.
        $text = if ($_ -match '^[\w./+=-]+$') { $_ } else { "'" + ($_ -replace "(['\u2018-\u201b])", '$1$1') + "'" }
        [System.Management.Automation.CompletionResult]::new($text, $_, 'ParameterValue', $_)
    }
}
