# Lumen starts zsh with ZDOTDIR pointing here. Put the user's ZDOTDIR back, run the user's
# own .zshenv, then add the integration. zsh reads the other startup files from the user's
# folder as usual.
if [[ -n ${LUMEN_ZSH_ZDOTDIR+x} ]]; then
  'builtin' 'export' ZDOTDIR="$LUMEN_ZSH_ZDOTDIR"
  'builtin' 'unset' 'LUMEN_ZSH_ZDOTDIR'
else
  'builtin' 'unset' 'ZDOTDIR'
fi

'builtin' 'typeset' _lumen_script="${${(%):-%x}:A:h}/lumen-integration"
{
  'builtin' 'typeset' _lumen_file="${ZDOTDIR-$HOME}/.zshenv"
  [[ ! -r $_lumen_file ]] || 'builtin' 'source' '--' "$_lumen_file"
} always {
  if [[ -o interactive && -r $_lumen_script ]]; then
    'builtin' 'autoload' '-Uz' '--' "$_lumen_script"
    lumen-integration
    'builtin' 'unfunction' 'lumen-integration'
  fi
  'builtin' 'unset' '_lumen_script' '_lumen_file'
}
