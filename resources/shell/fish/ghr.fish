#!/usr/bin/env fish

function ghr
    if contains -- "--help" $argv[1..]; or contains -- "-h" $argv[1..]
        command ghr $argv[1..]
        return
    end

    if test "$argv[1]" = "cd"
        set -l dir (command ghr path $argv[2..]); or return
        cd "$dir"
        return
    end

    # ghr prints the path to the repository to stdout, given --cd.
    if test "$argv[1]" = "clone" || test "$argv[1]" = "init"
        if contains -- "--cd" $argv[2..]
            set -l dir (command ghr $argv[1..]); or return
            if test -n "$dir"
                cd "$dir"
            end
            return
        end
    end

    command ghr $argv[1..]
end
