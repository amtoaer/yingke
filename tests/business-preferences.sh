# Test changing the requested quality without losing episode, position or pause.
wait_match 'session=1 ep=4 .*pause=true .*path=Direct' 50
sleep .8
click 179 736 431 736
wait_match 'pos=1[0-3]\..*pause=true .*path=Direct' 20
click 660 768
sleep 1.3
snap business-choices
click 774 305
wait_match 'stream source=catalogue session=2 ep=4 .*quality=720' 34
wait_match 'session=2 ep=4 pos=1[0-3]\..*pause=true .*path=Direct' 45
sleep .8
snap business-after-quality
key d
sleep .9
snap business-no-comments
key d
sleep .8
snap business-with-comments
