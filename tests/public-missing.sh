wait_match 'requested episode unavailable ep=4 listed=3' 48
sleep 4.5
snap web-missing
test ! -s "$OUTCOME"
! grep -qE 'player open|^stream source=' "$log" || exit 1
echo 'PASS website did not list episode 4'
