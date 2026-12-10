#!/usr/bin/env bash

__GHR=$(which ghr | head -n 1)

__ghr_contains() {
    for VAR in "${@:2}"; do
        if [ "$VAR" = "$1" ]; then
            return 0
        fi
    done

    return 1
}

ghr() {
    local arg

    for arg in "$@"; do
      if [ "$arg" = '-h' ] || [ "$arg" = '--help' ]; then
        $__GHR "$@"
        return
      fi
    done

    if [ "$#" -gt 1 ]; then
        if [ "$1" = "cd" ]; then
            local dir
            dir="$($__GHR path "${@:2}")" || return
            cd "$dir"
            return
        fi

        # ghr prints the path to the repository to stdout, given --cd.
        if { [ "$1" = "clone" ] || [ "$1" = "init" ]; } && __ghr_contains "--cd" "${@:2}"; then
            local dir
            dir="$($__GHR "$@")" || return
            if [ -n "$dir" ]; then
                cd "$dir"
            fi
            return
        fi
    fi

    $__GHR "$@"
}
