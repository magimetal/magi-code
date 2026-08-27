#!/bin/sh
# Run exactly one named test partition and append truthful health telemetry.
set -u
if [ "$#" -lt 2 ]; then
    echo "usage: $0 PARTITION COMMAND [ARG... ]" >&2
    exit 2
fi
partition=$1
shift
artifact=${TEST_HEALTH_ARTIFACT:-test-health.tsv}
if [ ! -s "$artifact" ]; then
    printf 'partition\tstatus\tduration_seconds\trun_id\tattempt\tsha\n' >> "$artifact"
fi
summary=${GITHUB_STEP_SUMMARY:-}
start=$(date +%s)
"$@"
status=$?
end=$(date +%s)
duration=$(( end - start ))
if [ "$status" -eq 0 ]; then result=pass; else result=fail; fi
printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$partition" "$result" "$duration" "${GITHUB_RUN_ID:-local}" "${GITHUB_RUN_ATTEMPT:-1}" "${GITHUB_SHA:-unknown}" >> "$artifact"
if [ -n "$summary" ]; then
    printf '%s\n' "- $partition: **$result**, ${duration} s, run ${GITHUB_RUN_ID:-local}, attempt ${GITHUB_RUN_ATTEMPT:-1}" >> "$summary"
fi
exit "$status"
