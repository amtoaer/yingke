wait_match 'session=1 ep=1 .*path=Direct' 32
p=$(pgrep -P "$app" -f 'yingke-mpv.*--worker'|head -1)
test -n "$p" && [[ "$(ps -o ppid= -p "$p" | tr -d ' ')" == "$app" ]]
# Deliberately terminate only the worker of our private test session.
kill -KILL "$p"
wait_match 'session=2 ep=1 .*audio=[0-9].*size=[1-9]' 28
sleep .8
snap recovery
