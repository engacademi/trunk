#compdef trunk
# Completion for trunk in zsh:  source <(trunk completions zsh)
_trunk() {
    local -a found
    found=("${(@f)$(trunk complete -- "${(@)words[2,CURRENT]}" 2>/dev/null)}")
    found=("${(@)found:#}")
    if (( ${#found} )); then
        compadd -a found
    else
        _files
    fi
}
# In a folder of completions this file is the function itself, and the first Tab already wants an answer.
if [[ ${funcstack[1]} == _trunk ]]; then
    _trunk "$@"
else
    compdef _trunk trunk
fi
