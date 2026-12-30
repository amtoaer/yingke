wait_match 'source=Catalogue entries=1 .*episodes=79$' 20
sleep 6
snap business-episodes
# The next arrow opens the 73–79 group. Its seventh button has no video.
click 424 700
sleep 2
snap business-episodes-last
click 790 746
wait_match 'stream unavailable session=1 ep=79 ' 10
if grep -q 'player open' "$log"; then exit 1; fi
