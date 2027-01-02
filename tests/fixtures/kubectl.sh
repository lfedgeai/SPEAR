#!/bin/sh
# Isolated command boundary for runtime tests / 运行时测试的隔离命令边界。
set -eu
printf '%s\n' "$1" >> "$KUBE_TEST_DIR/calls"
case "$1" in
    apply)
        shift
        while [ "$1" != "-f" ]; do shift; done
        cp "$2" "$KUBE_TEST_DIR/manifest"
        printf '%s' "$2" > "$KUBE_TEST_DIR/manifest-path"
        if [ "$KUBE_TEST_CASE" = apply_error ]; then
            printf 'apply rejected\n' >&2
            exit 1
        fi
        ;;
    get)
        case "$KUBE_TEST_CASE" in
            query_error|query_and_cleanup_error)
                printf 'query denied\n' >&2
                exit 1
                ;;
            timeout) printf 'False\n' ;;
            *) printf 'True\n' ;;
        esac
        ;;
    logs) printf 'line one\r\nline two\n\n' ;;
    delete)
        if [ "$KUBE_TEST_CASE" = query_and_cleanup_error ]; then
            printf 'cleanup denied\n' >&2
            exit 1
        fi
        ;;
    *) exit 2 ;;
esac
