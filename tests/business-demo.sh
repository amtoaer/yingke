# Drive the same fresh, private detail window as scripts/integration demo.
wait_match 'source=Catalogue entries=1 .*episodes=6' 30
sleep 3.4
snap demo-detail
if grep -q 'stream source=' "$log"; then exit 1; fi
click 540 770
wait_match 'stream source=catalogue session=1 ep=4 .*refreshed=true' 40
wait_match 'comments session=1 count=18' 20
wait_match 'ep=4 .*audio=[0-9].*pause=false .*path=Direct' 58
key i
sleep 1.2
snap demo-play
key space
sleep .9
test ! -s "$OUTCOME"
echo 'PASS interactive kit demo, clicked fourth episode, Direct and timed comments'
