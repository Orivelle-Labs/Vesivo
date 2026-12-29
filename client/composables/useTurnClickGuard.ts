// A completed turn can put a different action under the pointer, including
// “确认发送”. Never pass the second click of that gesture to the next turn.
// Some webviews restart the click count when the original button unmounts.
export function useTurnClickGuard() {
  let last: {key:string; at:number; x:number; y:number} | undefined;
  return (event:MouseEvent, key:string) => {
    if (!event.detail || !(event.target as Element).closest('.primary, .draft-actions button, .directions button')) {
      // An explicit navigation, edit or keyboard activation ends the gesture.
      last = undefined;
      return;
    }
    const {timeStamp:at,clientX:x,clientY:y} = event;
    if (last && last.key!==key && (event.detail>1 || (at-last.at<500 && Math.hypot(x-last.x,y-last.y)<=6))) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    last = {key,at,x,y};
  };
}
