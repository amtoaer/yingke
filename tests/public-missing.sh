wait_match 'requested episode unavailable ep=80 listed=[1-9]' 48
sleep 4.5
snap web-missing
test ! -s "$OUTCOME"
! grep -qE 'player open|^stream source=' "$log" || exit 1
echo 'PASS Hongguo did not list episode 80'
