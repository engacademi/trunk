# Completion for trunk in fish:  trunk completions fish > ~/.config/fish/completions/trunk.fish
function __trunk_words
    set -l words (commandline -opc) (commandline -ct)
    trunk complete -- $words[2..-1] 2>/dev/null
end
complete -c trunk -a '(__trunk_words)'
