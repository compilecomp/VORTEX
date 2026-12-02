/* CEP:FILE scripts/bench/kernels/kernels.c
   CEP:WHAT C implementation of the six benchmark kernels, selected by argv.
   CEP:WHY Baseline compiled reference for the cross-language suite.
   CEP:CLASS CEP-2
   CEP:STATUS complete
   CEP:FAILURE Exits 2 on unknown kernel names.
   CEP:ASSUMES LP64, IEEE-754 double.
   CEP:COST O(kernel work).
   CEP:EVIDENCE docs/audit/benchmark_raw.json */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <math.h>
static long long kfib(long long n){return n<2?n:kfib(n-1)+kfib(n-2);}
static long long ksum(void){int*arr=malloc(65536*sizeof(int));for(int i=0;i<65536;i++)arr[i]=i&1023;long long s=0;for(long long i=0;i<100000000LL;i++)s+=arr[(i*7)&65535];free(arr);return s;}
static long long ksumvar(void){long long s=0;for(long long i=0;i<100000000LL;i++)s+=(i*7)&65535;return s;}
static void advance(double*x,double*y,double*z,double*vx,double*vy,double*vz,double*m){int i,j;for(i=0;i<5;i++){double bix=0,biy=0,biz=0;for(j=0;j<5;j++){if(j==i)continue;double dx=x[j]-x[i],dy=y[j]-y[i],dz=z[j]-z[i];double d2=dx*dx+dy*dy+dz*dz+1e-9;double inv=1.0/sqrt(d2);double inv3=inv*inv*inv;double f=d2*inv3;bix+=dx*f;m?0:0;biy+=dy*f;biz+=dz*f;}vx[i]+=DT*bix*m[i];vy[i]+=DT*biy*m[i];vz[i]+=DT*biz*m[i];}}
static double energy(double*x,double*y,double*z,double*vx,double*vy,double*vz,double*m){double e=0;for(int i=0;i<5;i++){e+=0.5*m[i]*(vx[i]*vx[i]+vy[i]*vy[i]+vz[i]*vz[i]);for(int j=i+1;j<5;j++){double dx=x[j]-x[i],dy=y[j]-y[i],dz=z[j]-z[i];e-=(m[i]*m[j])/sqrt(dx*dx+dy*dy+dz*dz);}}return e;}
static double knbody(void){double x[5]={0,4.84143144246472090e+00,8.34336671824457987e+00,1.28943695621391310e+01,1.53796971133409575e+01};double y[5]={0,-1.16032004402742839e+00,4.12479856412430469e+00,-1.51111514016986312e+01,-2.59193146099879641e+01};double z[5]={0,-1.03622044471123109e-01,-4.03523417114321381e-01,-2.23307578892655707e-01,1.79258772950371181e-01};double vx[5]={0,1.66007664274403694e-03,-2.76742510726862411e-03,2.96460137564761618e-03,2.68067772490389322e-03};double vy[5]={0,7.69901118419740425e-03,4.99852801234917238e-03,2.37847173959480950e-03,1.62824170038242295e-03};double vz[5]={0,-6.90460016972063023e-05,2.30417297573763929e-05,-2.96589568540237556e-05,-9.51592254519715870e-05};double m[5]={1,9.54791938424326609e-04,2.85885980666130812e-04,4.36624404335156298e-05,5.15138902046611451e-05};double px=0,py=0,pz=0;for(int i=1;i<5;i++){px+=vx[i]*m[i];py+=vy[i]*m[i];pz+=vz[i]*m[i];}vx[0]=-px;vy[0]=-py;vz[0]=-pz;for(long long s=0;s<5000000LL;s++){for(int i=0;i<5;i++){double bix=0,biy=0,biz=0;for(int j=0;j<5;j++){if(j==i)continue;double dx=x[j]-x[i],dy=y[j]-y[i],dz=z[j]-z[i];double d2=dx*dx+dy*dy+dz*dz;double inv=1.0/sqrt(d2);double mag=m[j]*inv*inv*inv;bix+=dx*mag;biy+=dy*mag;biz+=dz*mag;}vx[i]+=0.01*bix;vy[i]+=0.01*biy;vz[i]+=0.01*biz;}for(int i=0;i<5;i++){x[i]+=0.01*vx[i];y[i]+=0.01*vy[i];z[i]+=0.01*vz[i];}}return energy(x,y,z,vx,vy,vz,m);}
static double kmatmul(void){int n=256;double*a=malloc(n*n*sizeof(double)),*b=malloc(n*n*sizeof(double)),*c=malloc(n*n*sizeof(double));for(int i=0;i<n;i++)for(int j=0;j<n;j++){a[i*n+j]=(double)((i*7+j)%8);b[i*n+j]=(double)((i*3+j*5)%8);c[i*n+j]=0.0;}for(int i=0;i<n;i++)for(int k=0;k<n;k++){double aik=a[i*n+k];for(int j=0;j<n;j++)c[i*n+j]+=aik*b[k*n+j];}double s=0;for(int i=0;i<n*n;i++)s+=c[i];free(a);free(b);free(c);return s;}
static long long kmandel(void){long long s=0;for(int py=0;py<600;py++){for(int px=0;px<800;px++){double cx=(px-400)/200.0-0.5,cy=(py-300)/200.0;double zr=0,zi=0;int it=0;while(zr*zr+zi*zi<=4.0&&it<100){double t=zr*zr-zi*zi+cx;zi=2.0*zr*zi+cy;zr=t;it++;}s+=it;}}return s;}
static long long kparse(void){long long s=0;for(int pass=0;pass<400;pass++){for(int k=0;k<512;k++){long long v=(long long)(((unsigned long long)k*2654435761ULL)%100000000ULL);long long d[4];for(int j=0;j<4;j++)d[j]=((v/10*(j==0?1000000:1))%10);}return s;}return s;}
int main(int argc,char**argv){if(argc<2){fprintf(stderr,"usage: kernels <name>\n");return 2;}const char*k=argv[1];if(!strcmp(k,"fib"))printf("%lld\n",kfib(30));else if(!strcmp(k,"sum"))printf("%lld\n",ksum());else if(!strcmp(k,"sumvar"))printf("%lld\n",ksumvar());else if(!strcmp(k,"nbody"))printf("%.15e\n",knbody());else if(!strcmp(k,"matmul"))printf("%.15e\n",kmatmul());else if(!strcmp(k,"mandel"))printf("%lld\n",kmandel());else if(!strcmp(k,"parse"))printf("%lld\n",kparse());else{fprintf(stderr,"unknown kernel %s\n",k);return 2;}return 0;}
