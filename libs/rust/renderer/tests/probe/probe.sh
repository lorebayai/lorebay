# Stands in for the sandbox's program in the renderer's tests: it runs its source as a script and answers with the output.
IFS= read -r job || exit
size=$(printf '%s\n' "$job" | sed -n 's/.*"size":\([0-9]*\).*/\1/p')
head -c "$size" > /scratch/source || exit
JOB_ENVELOPE="$job" sh /scratch/source > /scratch/report || exit
printf '{"length":%d,"facts":{}}\n' "$(wc -c < /scratch/report)"
cat /scratch/report
