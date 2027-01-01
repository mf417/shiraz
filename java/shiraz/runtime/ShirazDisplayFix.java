package shiraz.runtime;
public final class ShirazDisplayFix {
 private ShirazDisplayFix(){}
 public static int density(int width,int height,int density){
  String override=System.getenv("SHIRAZ_DISPLAY_DENSITY");
  if(override!=null&&!override.isEmpty()){
   try{int value=Integer.parseInt(override.trim());if(value>=120&&value<=1280)return value;}catch(NumberFormatException ignored){}
  }
  int shorter=Math.min(width,height);
  if(density==160&&shorter>=480){
   return Math.max(120,Math.min(1280,Math.round(160f*shorter/420f)));
  }
  return density;
 }
 public static int[] adjust(int[] geometry){
  if(geometry!=null&&geometry.length>=3)geometry[2]=density(geometry[0],geometry[1],geometry[2]);
  return geometry;
 }
}
