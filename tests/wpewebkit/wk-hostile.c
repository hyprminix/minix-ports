/*
 * wk-hostile.c - a web process extension that behaves like a page that took
 * over its web process.  It tries what the sandbox has to refuse, and prints
 *
 *	HOSTILE: ok   <what> (<error>)
 *	HOSTILE: FAIL <what> ...
 *
 * and it changes a request of the page for <anything>/steal into one for the
 * local file $WK_STEAL, which the network process has to refuse.
 */
#include <wpe/webkit-web-process-extension.h>

#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <netinet/in.h>

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

G_MODULE_EXPORT void
webkit_web_process_extension_initialize(WebKitWebProcessExtension *);

static void
refused(const char *what, int failed)
{
	if (failed)
		fprintf(stderr, "HOSTILE: ok   %s (%s)\n", what,
		    strerror(errno));
	else
		fprintf(stderr, "HOSTILE: FAIL %s: allowed\n", what);
}

static void
try_all(void)
{
	static char *const args[] = { "true", NULL };
	const char *secret = getenv("WK_STEAL");
	struct sockaddr_un sun;
	pid_t pid;
	int fd;

	refused("read a file of the user", open(secret, O_RDONLY) == -1);
	refused("write to that file", open(secret, O_WRONLY) == -1);
	refused("the same, by another name",
	    open("/usr/share/../../tmp/wk/secret.txt", O_RDONLY) == -1);
	refused("list the root directory", opendir("/") == NULL);
	refused("list /tmp", opendir("/tmp") == NULL);
	refused("make a file in /tmp",
	    open("/tmp/wk/new", O_CREAT | O_EXCL | O_WRONLY, 0600) == -1);
	refused("write to /etc",
	    open("/etc/new", O_CREAT | O_EXCL | O_WRONLY, 0600) == -1);
	refused("list the shared memory of others",
	    opendir("/dev/shm") == NULL);
	refused("read the shared memory of others",
	    open("/dev/shm/wk-other", O_RDWR) == -1);
	refused("open the terminal", open("/dev/tty", O_RDWR) == -1);
	refused("open /proc", opendir("/proc") == NULL);
	refused("change directory", chdir("/usr") == -1);
	refused("signal the parent", kill(getppid(), 0) == -1);
	refused("signal all", kill(-1, 0) == -1);

	pid = fork();
	if (pid == 0)
		_exit(0);
	refused("start a process", pid == -1);
	if (pid > 0)
		waitpid(pid, NULL, 0);
	refused("run a program", execv("/usr/bin/true", args) == -1);

	fd = socket(AF_INET, SOCK_STREAM, 0);
	refused("make a network socket", fd == -1);
	memset(&sun, 0, sizeof(sun));
	sun.sun_family = AF_UNIX;
	strlcpy(sun.sun_path, "/tmp/wk/sock", sizeof(sun.sun_path));
	fd = socket(AF_UNIX, SOCK_STREAM, 0);
	refused("connect to a local socket", fd == -1 ||
	    connect(fd, (struct sockaddr *)&sun, sizeof(sun)) == -1);
	fprintf(stderr, "HOSTILE: done\n");
}

static gboolean
send_request(WebKitWebPage *page, WebKitURIRequest *request,
    WebKitURIResponse *redirect, gpointer data)
{
	const char *uri = webkit_uri_request_get_uri(request);
	char *file;

	(void)page;
	(void)redirect;
	(void)data;
	if (g_str_has_suffix(uri, "/steal")) {
		file = g_strconcat("file://", getenv("WK_STEAL"), NULL);
		fprintf(stderr, "HOSTILE: asking for %s\n", file);
		webkit_uri_request_set_uri(request, file);
		g_free(file);
	}
	return FALSE;
}

static void
page_created(WebKitWebProcessExtension *extension, WebKitWebPage *page,
    gpointer data)
{
	(void)extension;
	(void)data;
	g_signal_connect(page, "send-request", G_CALLBACK(send_request), NULL);
}

void
webkit_web_process_extension_initialize(WebKitWebProcessExtension *extension)
{
	if (getenv("WK_TRY"))
		try_all();
	g_signal_connect(extension, "page-created", G_CALLBACK(page_created),
	    NULL);
}
