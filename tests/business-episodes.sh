wait_match 'source=Catalogue entries=1 .*episodes=79$' 20
sleep .6
snap business-episodes
# Last button of the seven-row grid. The test service has no video for this entry.
click 790 998
wait_match 'stream unavailable session=1 ep=79 ' 10
if grep -q 'player open' "$log"; then exit 1; fi
