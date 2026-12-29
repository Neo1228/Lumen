# Lumen's zsh integration: prompt marks (OSC 133) and the working directory (OSC 7).
# The hooks are added at the first prompt, after every startup file has run.
builtin typeset -g _lumen_ran=0 _lumen_foreign=0
# Tagged, so the user's own marks are never mistaken for ours.
builtin typeset -g _lumen_a=$'%{\e]133;A;lumen=1\a%}' _lumen_b=$'%{\e]133;B;lumen=1\a%}'
builtin typeset -ga precmd_functions preexec_functions
precmd_functions+=(_lumen_init)

_lumen_init() {
  builtin local -i ret=$?
  # `ksh_arrays` users would otherwise keep only the first hook.
  () {
    builtin emulate -L zsh
    precmd_functions=(${precmd_functions:#_lumen_init} _lumen_precmd)
    preexec_functions+=(_lumen_preexec)
  }
  # Covers a theme that rebuilds PS1 after our precmd.
  builtin autoload -Uz add-zle-hook-widget &&
    add-zle-hook-widget line-init _lumen_line_init 2>/dev/null
  _lumen_precmd $ret
}

# Whether the user's setup writes the marks itself; ours are then left out.
_lumen_check_foreign() {
  builtin emulate -L zsh
  builtin local a=$_lumen_a b=$_lumen_b f
  builtin local prompts=${${PS1//$a/}//$b/}$PS2
  _lumen_foreign=0
  if [[ $prompts == *']133;'* || ${POWERLEVEL9K_TERM_SHELL_INTEGRATION-} == true ]] ||
    (( $+functions[iterm2_prompt_mark] )); then
    _lumen_foreign=1
  else
    for f in precmd preexec $precmd_functions $preexec_functions; do
      [[ $f != _lumen_* && ${functions[$f]-} == *'133;'* ]] && _lumen_foreign=1
    done
  fi
  (( _lumen_foreign )) && PS1=${${PS1//$a/}//$b/}
  (( _lumen_foreign ))
}

_lumen_precmd() {
  builtin local -i ret=${1:-$?}
  builtin local percent=0
  [[ -o prompt_percent ]] && percent=1
  builtin emulate -L zsh
  # A plugin redrawing the prompt from the line editor is not a new prompt.
  builtin zle && return
  builtin local dir=${PWD//[[:cntrl:]]}
  builtin print -rn -- $'\e]7;file://'"${HOST//[[:cntrl:]]}${dir//\%/%25}"$'\a'
  _lumen_check_foreign && return
  if (( _lumen_ran )); then
    builtin print -n "\e]133;D;$ret\a"
    _lumen_ran=0
  fi
  if (( percent )) && [[ $PS1 != *$_lumen_a* ]]; then
    # A lone trailing % would join the %{ of the end mark.
    [[ $PS1 == *[^%]% || $PS1 == % ]] && PS1+=%
    PS1=$_lumen_a$PS1$_lumen_b
  fi
  # Stay last, so a theme's own precmd cannot overwrite the marks after us.
  [[ ${precmd_functions[-1]} == _lumen_precmd ]] ||
    precmd_functions=(${precmd_functions:#_lumen_precmd} _lumen_precmd)
}

_lumen_line_init() {
  [[ $PS1 == *$'\e]133;A'* ]] && return
  _lumen_check_foreign && return
  builtin print -n '\e]133;A;lumen=1\a\e]133;B;lumen=1\a' >$TTY
}

_lumen_preexec() {
  (( _lumen_foreign )) && return
  # The command line travels with the mark: the screen also holds any right-hand prompt.
  _lumen_encode "${1:-$3}"
  builtin print -rn -- $'\e]133;C'"$REPLY"$'\a'
  _lumen_ran=1
}

# `;cmdline_url=` and the percent-encoded bytes of $1, or nothing when too long to send.
_lumen_encode() {
  builtin emulate -L zsh
  setopt no_multibyte extended_glob
  builtin local MATCH MBEGIN MEND
  REPLY=
  (( $#1 <= 4000 )) &&
    REPLY=";cmdline_url=${1//(#m)[^A-Za-z0-9_.\/ -]/%${(l:2::0:)$(([##16]#MATCH))}}"
}
