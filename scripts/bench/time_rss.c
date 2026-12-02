/* CEP:FILE scripts/bench/time_rss.c
   CEP:WHAT getrusage timing wrapper: forks argv, waits, prints
           "WALL_NS<TAB>RSS_KB<TAB>EXIT" measured around the child.
   CEP:WHY /usr/bin/time is absent in this container; peak RSS and wall
           time must come from the kernel, not from the shell.
   CEP:CLASS CEP-2
   CEP:STATUS complete
   CEP:FAILURE Exits 2 on bad usage; prints exit status of the child; a
           signal-killed child reports 128+signo per waitpid convention.
   CEP:ASSUMES Linux wait4/getrusage; CLOCK_MONOTONIC available.
   CEP:COST O(1) besides the child itself.
   CEP:EVIDENCE docs/audit/benchmark_raw.json */
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/resource.h>
#include <time.h>

int main(int argc, char **argv)
{
	if (argc < 2) {
		fprintf(stderr, "usage: time_rss <cmd> [args...]\n");
		return 2;
	}
	struct timespec t0, t1;
	clock_gettime(CLOCK_MONOTONIC, &t0);
	pid_t pid = fork();
	if (pid < 0) {
		perror("fork");
		return 2;
	}
	if (pid == 0) {
		execvp(argv[1], &argv[1]);
		perror("execvp");
		_exit(127);
	}
	int status = 0;
	struct rusage ru;
	if (wait4(pid, &status, 0, &ru) < 0) {
		perror("wait4");
		return 2;
	}
	clock_gettime(CLOCK_MONOTONIC, &t1);
	long long wall_ns = (long long)(t1.tv_sec - t0.tv_sec) * 1000000000LL
	    + (t1.tv_nsec - t0.tv_nsec);
	int code;
	if (WIFEXITED(status)) {
		code = WEXITSTATUS(status);
	} else if (WIFSIGNALED(status)) {
		code = 128 + WTERMSIG(status);
	} else {
		code = 125;
	}
	printf("%lld\t%ld\t%d\n", wall_ns, ru.ru_maxrss, code);
	return 0;
}
