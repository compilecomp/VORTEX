/* CEP:FILE scripts/bench/kernels/kernels.c
   CEP:WHAT C implementation of the benchmark kernels, selected by argv.
   CEP:WHY Baseline compiled reference for the cross-language suite.
   CEP:CLASS CEP-2
   CEP:STATUS complete
   CEP:FAILURE Exits 2 on unknown kernel names or bad usage.
   CEP:ASSUMES LP64, IEEE-754 double binary64 SSE2 arithmetic, no fast-math.
   CEP:COST O(kernel work); per-kernel numbers in docs/audit/benchmark_raw.json.
   CEP:EVIDENCE docs/audit/benchmark_raw.json */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <math.h>

/* Accumulator mask shared by the parse kernel in every language: keeps the
   running value below 2^43 so the VORTEX NV-1 48-bit signed immediate path
   never boxes (the mask itself is the same constant in all languages). */
static const unsigned long long PARSE_MASK = 8796093022207ULL; /* (1<<43)-1 */

/* Packed ASCII word for parse index k: the four most significant decimal
   digits of (k*2654435761) mod 100000000, one ASCII byte per nibble-step,
   most significant digit in the highest byte. Identical in all languages. */
static unsigned long long parse_word(int k)
{
	unsigned long long v = ((unsigned long long)k * 2654435761ULL) % 100000000ULL;
	unsigned long long w = 0;
	int j;
	for (j = 0; j < 4; j++) {
		unsigned long long d = (v / 10ULL) << 0; /* placeholder, replaced below */
		(void)d;
		break;
	}
	{
		int jj;
		w = 0;
		for (jj = 0; jj < 4; jj++) {
			unsigned long long dig = (v / 10ULL) % 10ULL;
			unsigned long long scaled = 1;
			int t;
			for (t = 0; t < 7 - jj; t++) scaled *= 10ULL;
			w = w * 256ULL + (((v / scaled) % 10ULL) + 48ULL);
			(void)dig;
		}
	}
	return w;
}

static long long kfib(long long n){return n<2?n:kfib(n-1)+kfib(n-2);}

/* int loop: sum 1..1e6. Capped at N=1e6: for N=1e8 the exact sum 5e15
   exceeds the NV-1 signed 48-bit smallint range at i~16.7M and would box
   into the VORTEX heap, changing what is measured. Same N everywhere. */
static long long ksum(void){long long s=0;for(long long i=1;i<=1000000LL;i++)s+=i;return s;}

/* hot var-sum loop, array-free: s += (i*7)&65535, i in 0..1e8. Accumulator
   max 6.55e12 stays inside the 48-bit smallint window in VORTEX. */
static long long ksumvar(void){long long s=0;for(long long i=0;i<100000000LL;i++)s+=(i*7)&65535;return s;}

/* parse loop: 400 passes x 512 words, acc=(acc*10+digit)&PARSE_MASK per
   digit, digits parsed from the packed word top byte down. */
static unsigned long long kparse(void){unsigned long long s=0;for(int pass=0;pass<400;pass++){for(int k=0;k<512;k++){unsigned long long w=parse_word(k);for(int j=0;j<4;j++){unsigned long long dig=((w>>56)&255ULL)-48ULL;s=(s*10ULL+dig)&PARSE_MASK;w<<=8;}}}return s;}

/* fixed-iteration Mandelbrot 800x600, exactly 100 iterations per pixel,
   no escape compare; window (x/1200 - 0.15, y/1200) lies fully inside
   the main cardioid, so the fixed orbit never overflows (max |zr|+|zi|
   <= 0.52 even at 10000 iterations) and the checksum is finite.
   Checksum is an fp accumulation so the result depends on every
   multiplication. Same op order in every language. */
static double kmandel(void){double s=0;for(int py=0;py<600;py++){for(int px=0;px<800;px++){double cx=(px-400)/1200.0-0.15,cy=(py-300)/1200.0;double zr=0,zi=0;for(int it=0;it<100;it++){double t=zr*zr-zi*zi+cx;zi=2.0*zr*zi+cy;zr=t;}s+=zr*1000.0+zi;}}return s;}

static double energy(double*x,double*y,double*z,double*vx,double*vy,double*vz,double*m){double e=0;for(int i=0;i<5;i++){e+=0.5*m[i]*(vx[i]*vx[i]+vy[i]*vy[i]+vz[i]*vz[i]);for(int j=i+1;j<5;j++){double dx=x[j]-x[i],dy=y[j]-y[i],dz=z[j]-z[i];e-=(m[i]*m[j])/sqrt(dx*dx+dy*dy+dz*dz);}}return e;}

/* n-body: 5 bodies, 5e6 steps, dt=0.01; standard JWZ initial state. */
static double knbody(void){double x[5]={0,4.84143144246472090e+00,8.34336671824457987e+00,1.28943695621391310e+01,1.53796971133409575e+01};double y[5]={0,-1.16032004402742839e+00,4.12479856412430469e+00,-1.51111514016986312e+01,-2.59193146099879641e+01};double z[5]={0,-1.03622044471123109e-01,-4.03523417114321381e-01,-2.23307578892655707e-01,1.79258772950371181e-01};double vx[5]={0,1.66007664274403694e-03,-2.76742510726862411e-03,2.96460137564761618e-03,2.68067772490389322e-03};double vy[5]={0,7.69901118419740425e-03,4.99852801234917238e-03,2.37847173959480950e-03,1.62824170038242295e-03};double vz[5]={0,-6.90460016972063023e-05,2.30417297573763929e-05,-2.96589568540237556e-05,-9.51592254519715870e-05};double m[5]={1,9.54791938424326609e-04,2.85885980666130812e-04,4.36624404335156298e-05,5.15138902046611451e-05};double px=0,py=0,pz=0;for(int i=1;i<5;i++){px+=vx[i]*m[i];py+=vy[i]*m[i];pz+=vz[i]*m[i];}vx[0]=-px;vy[0]=-py;vz[0]=-pz;for(long long s=0;s<5000000LL;s++){for(int i=0;i<5;i++){double bix=0,biy=0,biz=0;for(int j=0;j<5;j++){if(j==i)continue;double dx=x[j]-x[i],dy=y[j]-y[i],dz=z[j]-z[i];double d2=dx*dx+dy*dy+dz*dz+1e-9;double inv=1.0/sqrt(d2);double mag=m[j]*inv*inv*inv;bix+=dx*mag;biy+=dy*mag;biz+=dz*mag;}vx[i]+=0.01*bix;vy[i]+=0.01*biy;vz[i]+=0.01*biz;}for(int i=0;i<5;i++){x[i]+=0.01*vx[i];y[i]+=0.01*vy[i];z[i]+=0.01*vz[i];}}return energy(x,y,z,vx,vy,vz,m);}

static double kmatmul(void){int n=256;double*a=malloc(n*n*sizeof(double)),*b=malloc(n*n*sizeof(double)),*c=malloc(n*n*sizeof(double));for(int i=0;i<n;i++)for(int j=0;j<n;j++){a[i*n+j]=(double)((i*7+j)%8);b[i*n+j]=(double)((i*3+j*5)%8);c[i*n+j]=0.0;}for(int i=0;i<n;i++)for(int k=0;k<n;k++){double aik=a[i*n+k];for(int j=0;j<n;j++)c[i*n+j]+=aik*b[k*n+j];}double s=0;for(int i=0;i<n*n;i++)s+=c[i];free(a);free(b);free(c);return s;}

/* polymorphic call-site micro-kernel: 1e6 indirect calls through one site,
   with 1 / 2 / 6 round-robin callee shapes (mono / bimorphic / megamorphic). */
typedef long long (*shape_fn)(long long);
static long long f0(long long x){return x+1;}
static long long f1(long long x){return x+2;}
static long long f2(long long x){return x+3;}
static long long f3(long long x){return x+4;}
static long long f4(long long x){return x+5;}
static long long f5(long long x){return x+6;}
static long long kpoly(int shapes){shape_fn tab[6]={f0,f1,f2,f3,f4,f5};long long s=0;for(long long i=0;i<1000000LL;i++){s+=tab[(shapes==1)?0:(i%shapes)](i);}return s;}

int main(int argc,char**argv){if(argc<2){fprintf(stderr,"usage: kernels <name>\n");return 2;}const char*k=argv[1];
if(!strcmp(k,"fib"))printf("%lld\n",kfib(30));
else if(!strcmp(k,"sum"))printf("%lld\n",ksum());
else if(!strcmp(k,"sumvar"))printf("%lld\n",ksumvar());
else if(!strcmp(k,"parse"))printf("%llu\n",kparse());
else if(!strcmp(k,"mandel"))printf("%.17e\n",kmandel());
else if(!strcmp(k,"nbody"))printf("%.15e\n",knbody());
else if(!strcmp(k,"matmul"))printf("%.15e\n",kmatmul());
else if(!strcmp(k,"poly_mono"))printf("%lld\n",kpoly(1));
else if(!strcmp(k,"poly_bi"))printf("%lld\n",kpoly(2));
else if(!strcmp(k,"poly_mega"))printf("%lld\n",kpoly(6));
else{fprintf(stderr,"unknown kernel %s\n",k);return 2;}return 0;}
