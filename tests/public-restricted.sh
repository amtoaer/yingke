wait_match 'stream unavailable session=1 ep=2' 48
sleep 2
snap web-restricted
test ! -s "$OUTCOME"
! grep -qE 'player open|^stream source=' "$log" || exit 1
echo 'PASS no direct source for website episode 2, no browser or mpv launched'
