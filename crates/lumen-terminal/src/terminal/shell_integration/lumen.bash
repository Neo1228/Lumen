# Lumen's bash integration, run as --init-file: the user's own startup files first, then
# prompt marks (OSC 133) and the working directory (OSC 7). Works from bash 3.2 on.
_lumen_login=
if [ -n "${LUMEN_BASH_LOGIN-}" ]; then
  builtin unset LUMEN_BASH_LOGIN
  _lumen_login=1
  [ -r /etc/profile ] && . /etc/profile
  for _lumen_file in ~/.bash_profile ~/.bash_login ~/.profile; do
    if [ -r "$_lumen_file" ]; then
      . "$_lumen_file"
      break
    fi
  done
  builtin unset _lumen_file
else
  [ -r ~/.bashrc ] && . ~/.bashrc
fi

# bash runs ~/.bash_logout only in its own login shells: do it on exit, before the user's
# EXIT trap, as bash does.
if [ -n "$_lumen_login" ]; then
  _lumen_left=
  __lumen_logout() {
    local ret=$?
    if [ -z "$_lumen_left" ]; then
      _lumen_left=1
      [ -r ~/.bash_logout ] && . ~/.bash_logout
    fi
    return "$ret"
  }
  # The builtin refuses outside a login shell.
  builtin declare -F logout >/dev/null || logout() {
    __lumen_logout
    builtin exit "$@"
  }
  # `trap -- 'command' EXIT`: the third word is the user's command.
  builtin eval "_lumen_words=($(builtin trap -p EXIT))"
  builtin trap __lumen_logout$'\n'"${_lumen_words[2]-}" EXIT
  builtin unset _lumen_words
fi
builtin unset _lumen_login

if [[ $- == *i* && ${PROMPT_COMMAND[*]-} != *__lumen_precmd* ]]; then

# Tagged, so the user's own marks are never mistaken for ours.
_lumen_a='\[\e]133;A;lumen=1\a\]'
_lumen_b='\[\e]133;B;lumen=1\a\]'
# Ends the continuation prompt, so its text is not read as part of the command.
_lumen_s='\[\e]133;B;k=s;lumen=1\a\]'
# bash 4.4 and later expand PS0 just before a command runs; the arithmetic in the offset
# runs in this shell and notes that one did.
_lumen_empty=
_lumen_c='\e]133;C\a${_lumen_empty:$((_lumen_ran=1,0)):0}'
_lumen_ran=
_lumen_armed=
_lumen_foreign=
_lumen_scanned=
_lumen_hooks=

# `local` without `builtin`: bash 3.2 splits the value on spaces otherwise.
__lumen_precmd() {
  local ret=$?
  local host=${HOSTNAME//[[:cntrl:]]/} dir=${PWD//[[:cntrl:]]/}
  builtin printf '\033]7;file://%s%s\007' "$host" "${dir//\%/%25}"
  if [ -n "${_lumen_ran-}" ]; then
    [ -n "$_lumen_foreign" ] || builtin printf '\033]133;D;%s\007' "$ret"
    _lumen_ran=
  fi
  return "$ret"
}

# Whether a hook of the user's writes the marks itself; looked at once, at the first prompt.
__lumen_scan_hooks() {
  local words="${PROMPT_COMMAND[*]-} ${precmd_functions[*]-} ${preexec_functions[*]-}"
  local name
  local -a names
  _lumen_scanned=1
  [[ $words == *'133;'* ]] && _lumen_hooks=1
  builtin declare -F iterm2_prompt_mark >/dev/null && _lumen_hooks=1
  words=${words//[;&|()]/ }
  IFS=$' \t\n' builtin read -r -d '' -a names <<<"$words"
  for name in "${names[@]}"; do
    [[ $name == __lumen_* ]] && continue
    [[ $(builtin declare -f "$name" 2>/dev/null) == *'133;'* ]] && _lumen_hooks=1
  done
}

# Whether the user's setup writes the marks itself; ours are then left out.
__lumen_foreign() {
  local prompts=${PS1//"$_lumen_a"/}
  local more=${PS2-} output=${PS0-}
  prompts=${prompts//"$_lumen_b"/}${more//"$_lumen_s"/}${output//"$_lumen_c"/}
  [ -n "$_lumen_scanned" ] || __lumen_scan_hooks
  [[ $prompts == *']133;'* || -n $_lumen_hooks ]]
}

__lumen_prompt_done() {
  local ret=$?
  if __lumen_foreign; then
    _lumen_foreign=1
    PS1=${PS1//"$_lumen_a"/}
    PS1=${PS1//"$_lumen_b"/}
    PS2=${PS2//"$_lumen_s"/}
    [ -z "${PS0-}" ] || PS0=${PS0//"$_lumen_c"/}
  else
    _lumen_foreign=
    [[ $PS1 == *"$_lumen_a"* ]] || PS1=$_lumen_a$PS1$_lumen_b
    [[ ${PS2-} == *"$_lumen_s"* ]] || PS2=${PS2-}$_lumen_s
    if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))); then
      [[ ${PS0-} == *"$_lumen_c"* ]] || PS0=${PS0-}$_lumen_c
    fi
  fi
  _lumen_armed=1
  return "$ret"
}

# Before bash 4.4: the first command after the prompt is the start of the output.
__lumen_preexec() {
  [ -n "${_lumen_armed-}" ] || return 0
  # Completion and key bindings run commands at the prompt.
  [ -z "${COMP_LINE-}${READLINE_LINE+x}" ] || return 0
  _lumen_armed=
  # After an empty line the next command is the prompt hook itself.
  [[ $BASH_COMMAND == __lumen_* ]] && return 0
  _lumen_ran=1
  [ -n "$_lumen_foreign" ] || builtin printf '\033]133;C\007'
}

if ((BASH_VERSINFO[0] < 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] < 4))); then
  if builtin declare -F __bp_install >/dev/null || [ -n "${bash_preexec_imported-}${__bp_imported-}" ]; then
    # bash-preexec owns the DEBUG trap and offers its own list.
    preexec_functions+=(__lumen_preexec)
  else
    _lumen_trap=$(builtin trap -p DEBUG)
    if [ -n "$_lumen_trap" ]; then
      # `trap -- 'command' DEBUG`: keep the command and run it after ours.
      builtin eval "_lumen_words=($_lumen_trap)"
      builtin trap '__lumen_preexec "$_"'$'\n'"${_lumen_words[2]}" DEBUG
      builtin unset _lumen_words
    else
      builtin trap '__lumen_preexec "$_"' DEBUG
    fi
    builtin unset _lumen_trap
  fi
fi

if [[ $(builtin declare -p PROMPT_COMMAND 2>/dev/null) == "declare -a"* ]]; then
  PROMPT_COMMAND=('__lumen_precmd 2>/dev/null' "${PROMPT_COMMAND[@]}" __lumen_prompt_done)
else
  PROMPT_COMMAND='__lumen_precmd 2>/dev/null'${PROMPT_COMMAND:+$'\n'$PROMPT_COMMAND}$'\n'__lumen_prompt_done
fi

fi
