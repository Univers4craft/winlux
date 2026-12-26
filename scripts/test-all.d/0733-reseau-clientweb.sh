# #733 : réseau du .NET intégré (prises sur ws2_32, WebClient sur WinHTTP,
# FtpWebRequest), témoin ClientWeb contre des serveurs HTTP et FTP locaux.
if [ "$quick" = 0 ]; then
    step "System.Net : prises, WebClient HTTP et FtpWebRequest (#733)" sh scripts/test-clientweb.sh
else
    skip "System.Net : prises, WebClient HTTP et FtpWebRequest (#733)" "mode rapide"
fi
