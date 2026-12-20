import{$r as e,Bt as t,bn as n,fo as r,js as i,ko as a}from"../../chunks/three.module-C7mI4JXP.js";import{FullScreenQuad as o,Pass as s}from"./Pass.js";const c={name:`DigitalGlitch`,uniforms:{tDiffuse:{value:null},tDisp:{value:null},byp:{value:0},amount:{value:.08},angle:{value:.02},seed:{value:.02},seed_x:{value:.02},seed_y:{value:.02},distortion_x:{value:.5},distortion_y:{value:.6},col_s:{value:.05}},vertexShader:`

		varying vec2 vUv;
		void main() {
			vUv = uv;
			gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );
		}`,fragmentShader:`

		uniform int byp; //should we apply the glitch ?

		uniform sampler2D tDiffuse;
		uniform sampler2D tDisp;

		uniform float amount;
		uniform float angle;
		uniform float seed;
		uniform float seed_x;
		uniform float seed_y;
		uniform float distortion_x;
		uniform float distortion_y;
		uniform float col_s;

		varying vec2 vUv;


		float rand(vec2 co){
			return fract(sin(dot(co.xy ,vec2(12.9898,78.233))) * 43758.5453);
		}

		void main() {
			if(byp<1) {
				vec2 p = vUv;
				float xs = floor(gl_FragCoord.x / 0.5);
				float ys = floor(gl_FragCoord.y / 0.5);
				//based on staffantans glitch shader for unity https://github.com/staffantan/unityglitch
				float disp = texture2D(tDisp, p*seed*seed).r;
				if(p.y<distortion_x+col_s && p.y>distortion_x-col_s*seed) {
					if(seed_x>0.){
						p.y = 1. - (p.y + distortion_y);
					}
					else {
						p.y = distortion_y;
					}
				}
				if(p.x<distortion_y+col_s && p.x>distortion_y-col_s*seed) {
					if(seed_y>0.){
						p.x=distortion_x;
					}
					else {
						p.x = 1. - (p.x + distortion_x);
					}
				}
				p.x+=disp*seed_x*(seed/5.);
				p.y+=disp*seed_y*(seed/5.);
				//base from RGB shift shader
				vec2 offset = amount * vec2( cos(angle), sin(angle));
				vec4 cr = texture2D(tDiffuse, p + offset);
				vec4 cga = texture2D(tDiffuse, p);
				vec4 cb = texture2D(tDiffuse, p - offset);
				gl_FragColor = vec4(cr.r, cga.g, cb.b, cga.a);
				//add noise
				vec4 snow = 200.*amount*vec4(rand(vec2(xs * seed,ys * seed*50.))*0.2);
				gl_FragColor = gl_FragColor+ snow;
			}
			else {
				gl_FragColor=texture2D (tDiffuse, vUv);
			}
		}`};var l=class extends s{constructor(e=64){super(),this.uniforms=i.clone(c.uniforms),this.material=new a({uniforms:this.uniforms,vertexShader:c.vertexShader,fragmentShader:c.fragmentShader}),this.goWild=!1,this._heightMap=this._generateHeightmap(e),this.uniforms.tDisp.value=this._heightMap,this._fsQuad=new o(this.material),this._curF=0,this._randX=0,this._generateTrigger()}render(t,n,r){this.uniforms.tDiffuse.value=r.texture,this.uniforms.seed.value=Math.random(),this.uniforms.byp.value=0,this._curF%this._randX==0||this.goWild==1?(this.uniforms.amount.value=Math.random()/30,this.uniforms.angle.value=e.randFloat(-Math.PI,Math.PI),this.uniforms.seed_x.value=e.randFloat(-1,1),this.uniforms.seed_y.value=e.randFloat(-1,1),this.uniforms.distortion_x.value=e.randFloat(0,1),this.uniforms.distortion_y.value=e.randFloat(0,1),this._curF=0,this._generateTrigger()):this._curF%this._randX<this._randX/5?(this.uniforms.amount.value=Math.random()/90,this.uniforms.angle.value=e.randFloat(-Math.PI,Math.PI),this.uniforms.distortion_x.value=e.randFloat(0,1),this.uniforms.distortion_y.value=e.randFloat(0,1),this.uniforms.seed_x.value=e.randFloat(-.3,.3),this.uniforms.seed_y.value=e.randFloat(-.3,.3)):this.goWild==0&&(this.uniforms.byp.value=1),this._curF++,this.renderToScreen?(t.setRenderTarget(null),this._fsQuad.render(t)):(t.setRenderTarget(n),this.clear&&t.clear(),this._fsQuad.render(t))}dispose(){this.material.dispose(),this._heightMap.dispose(),this._fsQuad.dispose()}_generateTrigger(){this._randX=e.randInt(120,240)}_generateHeightmap(i){let a=new Float32Array(i*i),o=i*i;for(let t=0;t<o;t++){let n=e.randFloat(0,1);a[t]=n}let s=new t(a,i,i,r,n);return s.needsUpdate=!0,s}};export{l as GlitchPass};